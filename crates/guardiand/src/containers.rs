//! Containers have a network of their own that the extension never sees. The packet filter of macOS sends their HTTPS
//! connections here, without any setting inside the container.
//!
//! Rules live in one named set in memory, never in a file of the system. They exist only while a container network does.

use crate::machines::{self, Judged};
use guardian_core::Store;
use guardian_proxy::{Error, Origin};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    sync::{Notify, watch},
    task::JoinSet,
};

/// The rule set of macOS itself includes everything below this name.
const RULES: &str = "com.apple/guardian-shield";
const PORT: u16 = 18443;
/// The same for connections without encryption.
const PLAIN: u16 = 18480;
/// Other programs with administrator rights can change the packet filter, and macOS tells nobody. So this often, and only
/// while there are containers, it is compared with what we set.
const LOOK: Duration = Duration::from_secs(5);
/// How often networks of other virtual machines are looked at again, while there are any.
const AGAIN: Duration = Duration::from_secs(60);
/// State: when our rules were last found missing and could not be put back.
pub const LOST: &str = "containers_lost";

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    gateway: Ipv4Addr,
    bits: u32,
}

impl Network {
    pub fn new(gateway: Ipv4Addr, bits: u32) -> Self {
        Self { gateway, bits }
    }
    pub fn overlaps(&self, other: &Self) -> bool {
        self.contains(other.gateway.into()) || other.contains(self.gateway.into())
    }
    pub fn contains(&self, ip: IpAddr) -> bool {
        let part = |ip: Ipv4Addr| ip.to_bits() >> (32 - self.bits.clamp(1, 32));
        matches!(ip, IpAddr::V4(ip) if part(ip) == part(self.gateway))
    }
    /// `plain` are the ports where packages could be asked for without encryption.
    fn rules(&self, plain: &BTreeSet<u16>) -> String {
        let (g, net) = (
            self.gateway,
            format!("{}/{}", Ipv4Addr::from_bits(self.gateway.to_bits() & (u32::MAX << (32 - self.bits.clamp(1, 32)))), self.bits),
        );
        let one = |port: u16, to: u16| format!("rdr pass inet proto tcp from {net} to ! {net} port {port} -> {g} port {to}\n");
        std::iter::once(one(443, PORT)).chain(plain.iter().filter(|p| **p != 443).map(|p| one(*p, PLAIN))).collect()
    }
}

/// Bridges whose members are all virtual machines. Internet sharing uses a bridge as well, but with real devices.
fn networks(ifconfig: &str) -> Vec<Network> {
    let mut found = Vec::new();
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in ifconfig.lines() {
        match blocks.last_mut() {
            Some(b) if line.starts_with([' ', '\t']) => b.push(line.trim()),
            _ => blocks.push(vec![line]),
        }
    }
    for b in blocks.iter().filter(|b| b[0].starts_with("bridge")) {
        let mut members = b.iter().filter_map(|l| l.strip_prefix("member: ")).peekable();
        if members.peek().is_none() || !members.all(|m| m.starts_with("vmenet")) {
            continue;
        }
        for l in b.iter().filter_map(|l| l.strip_prefix("inet ")) {
            let w: Vec<&str> = l.split(' ').collect();
            if let [address, "netmask", mask, ..] = w[..]
                && let (Ok(gateway), Ok(mask)) = (address.parse(), u32::from_str_radix(mask.trim_start_matches("0x"), 16))
                && mask.leading_ones() + mask.trailing_zeros() == 32
                && mask != 0
            {
                found.push(Network { gateway, bits: mask.leading_ones() });
            }
        }
    }
    found
}

pub fn current() -> Vec<Network> {
    Command::new("/sbin/ifconfig").arg("-a").output().map(|o| networks(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

fn pfctl(args: &[&str], input: &str) -> Result<String, Error> {
    let mut child = Command::new("/sbin/pfctl").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    child.stdin.take().ok_or("no input")?.write_all(input.as_bytes())?;
    let out = child.wait_with_output()?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(format!("pfctl: {}", text.trim()).into()) }
}

/// Whether the packet filter is on, and its main rules still lead to the ones below Apple's name, where ours are.
fn is_followed(info: &str, main: &str) -> bool {
    info.contains("Status: Enabled") && main.lines().any(|l| l.starts_with("rdr-anchor \"com.apple/*\""))
}

/// The addresses of a server, if it is on the internet. Everything else goes where the container meant it to go, so a name
/// never gets it further than it would have come by itself.
pub async fn public(name: &str, port: u16) -> Option<Vec<SocketAddr>> {
    let all: Vec<_> = tokio::net::lookup_host((name, port)).await.ok()?.collect();
    (!all.is_empty() && all.iter().all(|a| is_public(a.ip()))).then_some(all)
}

fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // 100.64 is shared by providers and used by private networks.
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && b & 0xc0 == 64))
        }
        // Only this range is given out for the internet.
        IpAddr::V6(ip) => ip.segments()[0] & 0xe000 == 0x2000,
    }
}

/// Where a redirected connection was meant to go. Slow, so only for the few that do not name a server on the internet.
pub fn destination(peer: SocketAddr) -> Option<SocketAddr> {
    find_destination(&pfctl(&["-s", "state"], "").ok()?, peer)
}

/// A line looks like `ALL tcp 192.168.64.1:18443 <- 1.1.1.1:443 <- 192.168.64.5:53422  ESTABLISHED:ESTABLISHED`.
fn find_destination(states: &str, peer: SocketAddr) -> Option<SocketAddr> {
    let peer = peer.to_string();
    states.lines().filter(|l| l.split_whitespace().any(|w| w == peer)).find_map(|l| {
        l.split_whitespace()
            .filter(|w| *w != peer)
            .filter_map(|w| w.trim_matches(['(', ')']).parse::<SocketAddr>().ok())
            .find(|a| ![PORT, PLAIN].contains(&a.port()))
    })
}

/// Holds the packet filter on while it is needed. macOS counts who needs it.
pub struct Filter {
    token: PathBuf,
    /// Whether the token is from this run. After a restart of the Mac an old one means nothing.
    ours: std::sync::atomic::AtomicBool,
    store: Arc<Store>,
    /// Our rules, as macOS writes them.
    loaded: Mutex<String>,
    told: Mutex<Option<Instant>>,
}

impl Filter {
    pub fn new(dir: &Path, store: Arc<Store>) -> Self {
        // Rules left behind by a crash stay until new ones take their place. Until then connections fail, instead of going
        // past us.
        Self { token: dir.join("pf-token"), ours: false.into(), store, loaded: Mutex::default(), told: Mutex::default() }
    }
    fn on(&self) -> Result<(), Error> {
        let old = fs::read_to_string(&self.token).ok();
        if old.is_some() && self.ours.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        let answer = pfctl(&["-E"], "")?;
        let token = answer.lines().find_map(|l| l.split_once("Token :")).ok_or("the packet filter gave no token")?.1.trim();
        fs::write(&self.token, token)?;
        self.ours.store(true, std::sync::atomic::Ordering::Relaxed);
        // Only now, so the filter never goes off in between.
        if let Some(old) = old {
            let _ = pfctl(&["-X", old.trim()], "");
        }
        Ok(())
    }
    fn load(&self, networks: &[Network], plain: &BTreeSet<u16>) -> Result<(), Error> {
        self.on()?;
        pfctl(&["-q", "-a", RULES, "-f", "-"], &networks.iter().map(|n| n.rules(plain)).collect::<String>())?;
        *self.loaded.lock().unwrap_or_else(|e| e.into_inner()) = pfctl(&["-q", "-a", RULES, "-s", "nat"], "")?;
        Ok(())
    }
    /// Whether macOS still sends connections to us. An error tells nothing.
    fn holds(&self) -> Result<bool, Error> {
        let ours = pfctl(&["-q", "-a", RULES, "-s", "nat"], "")? == *self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        Ok(ours && is_followed(&pfctl(&["-s", "info"], "")?, &pfctl(&["-q", "-s", "nat"], "")?))
    }
    /// Puts back what something else took away, and says so.
    fn guard(&self, networks: &[Network], plain: &BTreeSet<u16>) {
        let Ok(held) = self.holds() else { return };
        let lost = self.store.state(LOST).ok().flatten().is_some_and(|t| !t.is_empty());
        if held {
            if lost {
                self.tell("", "containers are checked again");
            }
            return;
        }
        // The filter may have been switched off together with what we asked for.
        self.ours.store(false, std::sync::atomic::Ordering::Relaxed);
        if self.load(networks, plain).is_ok() && matches!(self.holds(), Ok(true)) {
            // Some programs do this over and over. The history needs it once.
            let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
            if lost || told.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
                *told = Some(Instant::now());
                self.tell("", "something else changed the rules that send containers through the check, and they were put back");
            }
        } else if !lost {
            self.tell(&guardian_proxy::now().to_string(), "something else changed the packet filter, so containers are not checked");
        }
    }
    fn tell(&self, lost: &str, what: &str) {
        let _ = self.store.audit("containers", what);
        let _ = self.store.set_state(LOST, lost);
    }
    pub fn off(&self) {
        let _ = pfctl(&["-q", "-a", RULES, "-F", "all"], "");
        if let Ok(token) = fs::read_to_string(&self.token) {
            let _ = pfctl(&["-X", token.trim()], "");
            let _ = fs::remove_file(&self.token);
        }
    }
}

/// Follows the container networks as they come and go. `serve` takes connections until its task is stopped.
/// `plain` are the ports of connections without encryption that matter.
pub async fn run<F>(filter: Arc<Filter>, mut plain: watch::Receiver<BTreeSet<u16>>, serve: impl Fn(TcpListener, Network, bool) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let changed = Arc::new(Notify::new());
    if let Err(e) = watch(changed.clone()) {
        guardian_log::error!("the container redirect does not work: {e}");
        return;
    }
    if tokio::task::block_in_place(current).is_empty() {
        tokio::task::block_in_place(|| filter.off());
    }
    let (mut active, mut tasks) = ((Vec::new(), BTreeSet::new()), JoinSet::new());
    let mut machines = Machines::new(filter.store.clone());
    loop {
        // A new network counts as one of containers until it is known better.
        let networks = machines.without(tokio::task::block_in_place(current));
        let now = (networks, plain.borrow_and_update().clone());
        if now.0 != active.0 || (now != active && !now.0.is_empty()) {
            match apply(&filter, &now.0, &now.1, &serve, &mut tasks).await {
                Ok(()) => active = now,
                Err(e) => {
                    guardian_log::error!("the container redirect does not work: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            }
        }
        tokio::select! {
            _ = changed.notified() => {}
            // Ends with the service only.
            Ok(()) = plain.changed() => {}
            () = machines.judged() => {}
            () = tokio::time::sleep(LOOK), if !active.0.is_empty() => {
                tokio::task::block_in_place(|| filter.guard(&active.0, &active.1));
                continue;
            }
        }
        // One new network causes several messages.
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The networks that belong to other virtual machines, as far as that is known.
struct Machines {
    store: Arc<Store>,
    seen: Vec<Network>,
    others: Vec<Network>,
    /// The answer that is being looked for.
    next: Option<tokio::task::JoinHandle<Judged>>,
}

impl Machines {
    fn new(store: Arc<Store>) -> Self {
        let new = Self { store, seen: Vec::new(), others: Vec::new(), next: None };
        new.tell();
        new
    }
    /// Takes them out of `seen`, and asks about these networks if they changed.
    fn without(&mut self, mut seen: Vec<Network>) -> Vec<Network> {
        if seen != self.seen {
            self.seen.clone_from(&seen);
            self.settle(self.others.iter().filter(|o| seen.contains(o)).cloned().collect());
            self.ask(Duration::ZERO);
        }
        seen.retain(|n| !self.others.contains(n));
        seen
    }
    fn ask(&mut self, after: Duration) {
        if let Some(old) = self.next.take() {
            old.abort();
        }
        if !self.seen.is_empty() {
            let seen = self.seen.clone();
            self.next = Some(tokio::spawn(async move {
                tokio::time::sleep(after).await;
                machines::judge(seen).await
            }));
        }
    }
    /// Ends when there is a new answer. Never without a question.
    async fn judged(&mut self) {
        let Some(next) = &mut self.next else { return std::future::pending().await };
        let answer = next.await.unwrap_or(Judged { others: Vec::new(), open: true });
        self.next = None;
        if answer.open {
            self.ask(AGAIN);
        }
        self.settle(answer.others);
    }
    fn settle(&mut self, others: Vec<Network>) {
        if others != self.others {
            guardian_log::info!(networks = ?others, "networks of other virtual machines, which are not checked");
            self.others = others;
            self.tell();
        }
    }
    fn tell(&self) {
        let count = if self.others.is_empty() { String::new() } else { self.others.len().to_string() };
        if self.store.state(machines::STATE).ok().flatten().unwrap_or_default() != count {
            let _ = self.store.set_state(machines::STATE, &count);
        }
    }
}

async fn apply<F>(
    filter: &Filter,
    networks: &[Network],
    plain: &BTreeSet<u16>,
    serve: &impl Fn(TcpListener, Network, bool) -> F,
    tasks: &mut JoinSet<()>,
) -> Result<(), Error>
where
    F: Future<Output = ()> + Send + 'static,
{
    tasks.shutdown().await;
    if networks.is_empty() {
        tokio::task::block_in_place(|| filter.off());
        return Ok(());
    }
    // Someone has to listen before connections are sent here.
    for n in networks {
        tasks.spawn(serve(TcpListener::bind((n.gateway, PORT)).await?, n.clone(), false));
        if !plain.is_empty() {
            tasks.spawn(serve(TcpListener::bind((n.gateway, PLAIN)).await?, n.clone(), true));
        }
    }
    tokio::task::block_in_place(|| filter.load(networks, plain))
}

/// macOS tells about every change of a network address, so nothing has to be polled.
fn watch(changed: Arc<Notify>) -> std::io::Result<()> {
    // SAFETY: opens a socket and checks the result.
    let socket = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    if socket < 0 {
        return Err(std::io::Error::last_os_error());
    }
    std::thread::Builder::new().name("networks".into()).stack_size(128 << 10).spawn(move || {
        let mut b = [0u8; 2048];
        loop {
            // SAFETY: the buffer is as long as stated.
            let n = unsafe { libc::read(socket, b.as_mut_ptr().cast(), b.len()) };
            if n <= 0 {
                std::thread::sleep(Duration::from_secs(1));
            } else if n > 3 && matches!(i32::from(b[3]), libc::RTM_NEWADDR | libc::RTM_DELADDR | libc::RTM_IFINFO) {
                changed.notify_one();
            }
        }
    })?;
    Ok(())
}

/// Which project a container works for: the folder of the Mac that is mounted into it.
#[derive(Default)]
pub struct Projects(tokio::sync::Mutex<Option<(Instant, HashMap<IpAddr, String>)>>);

impl Projects {
    pub async fn of(&self, ip: IpAddr) -> String {
        let mut known = self.0.lock().await;
        // Addresses are given to new containers later.
        let fresh = known.as_ref().is_some_and(|(at, map)| at.elapsed() < Duration::from_secs(if map.contains_key(&ip) { 20 } else { 2 }));
        if !fresh {
            *known = Some((Instant::now(), tokio::task::spawn_blocking(ask).await.ok().flatten().unwrap_or_default()));
        }
        known.as_ref().and_then(|(_, map)| map.get(&ip).cloned()).unwrap_or_default()
    }
}

/// Asks the container service, which belongs to the person at the Mac. So that person asks, never root.
fn ask() -> Option<HashMap<IpAddr, String>> {
    let out = as_person(&["ls", "--format", "json"])?.output().ok()?;
    Some(mounts(&serde_json::from_slice(&out.stdout).ok()?))
}

/// Who sits at the Mac. `None` at the login window.
pub fn console() -> Option<u32> {
    fs::metadata("/dev/console").ok().map(|m| std::os::unix::fs::MetadataExt::uid(&m)).filter(|uid| *uid != 0)
}

/// Apple's `container`, run by the person at the Mac.
pub fn as_person(args: &[&str]) -> Option<Command> {
    let program = ["/opt/homebrew/bin/container", "/usr/local/bin/container"].into_iter().find(|p| Path::new(p).exists())?;
    // SAFETY: this call has no conditions.
    let mut command = if unsafe { libc::geteuid() } == 0 {
        let uid = console()?;
        let mut c = Command::new("/bin/launchctl");
        c.args(["asuser", &uid.to_string(), "/usr/bin/sudo", "-n", "-H", "-u", &format!("#{uid}"), program]);
        c
    } else {
        Command::new(program)
    };
    command.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    Some(command)
}

fn mounts(list: &Value) -> HashMap<IpAddr, String> {
    let mut found = HashMap::new();
    for c in list.as_array().into_iter().flatten() {
        let mounts = c["configuration"]["mounts"].as_array().into_iter().flatten();
        let folders: Vec<&Path> = mounts
            .filter(|m| m["type"].get("virtiofs").is_some())
            .filter_map(|m| m["source"].as_str().map(Path::new))
            .filter(|p| !p.starts_with("/Library"))
            .collect();
        let project = folders.iter().find_map(|p| crate::process::project(p)).or_else(|| folders.first().map(|p| p.to_path_buf()));
        let networks = [&c["networks"], &c["status"]["networks"]].into_iter().filter_map(Value::as_array).flatten();
        for address in networks.filter_map(|n| n["ipv4Address"].as_str().or_else(|| n["address"].as_str())) {
            if let (Some(ip), Some(p)) = (address.split('/').next().and_then(|a| a.parse().ok()), &project) {
                found.insert(ip, p.display().to_string());
            }
        }
    }
    found
}

pub struct Container(pub String);
impl Origin for Container {
    fn resolve(&self) -> (String, String) {
        (self.0.clone(), "container".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_count_only_while_the_filter_follows_them() {
        let main = "nat-anchor \"com.apple/*\" all\nrdr-anchor \"com.apple/*\" all\n";
        assert!(is_followed("Status: Enabled for 0 days 01:02:03\n", main));
        assert!(!is_followed("Status: Disabled for 0 days 00:00:01\n", main));
        assert!(!is_followed("Status: Enabled\n", "nat-anchor \"com.apple/*\" all\n"));
    }

    /// Changes the packet filter of the machine, so only in a virtual one, and as root.
    #[test]
    #[ignore = "changes the packet filter"]
    fn rules_that_something_else_removed_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
        let lost = || store.state(LOST).unwrap().is_some_and(|t| !t.is_empty());
        let filter = Filter::new(dir.path(), store.clone());
        let (networks, plain) = ([Network { gateway: Ipv4Addr::new(10, 99, 0, 1), bits: 24 }], BTreeSet::from([80]));
        filter.load(&networks, &plain).unwrap();
        assert!(filter.holds().unwrap());
        for change in [&["-q", "-a", RULES, "-F", "all"][..], &["-q", "-d"]] {
            pfctl(change, "").unwrap();
            assert!(!filter.holds().unwrap(), "{change:?}");
            filter.guard(&networks, &plain);
            assert!(filter.holds().unwrap() && !lost(), "{change:?}");
        }
        pfctl(&["-q", "-a", RULES, "-f", "-"], "rdr pass inet proto tcp from any to any port 9 -> 127.0.0.1 port 9\n").unwrap();
        filter.guard(&networks, &plain);
        assert!(filter.holds().unwrap(), "other rules in place of ours");
        // The main rules are not ours to change.
        pfctl(&["-q", "-F", "nat"], "").unwrap();
        filter.guard(&networks, &plain);
        assert!(lost());
        pfctl(&["-q", "-f", "/etc/pf.conf"], "").unwrap();
        filter.guard(&networks, &plain);
        assert!(filter.holds().unwrap() && !lost());
        filter.off();
    }

    const IFCONFIG: &str = "en0: flags=8863<UP> mtu 1500\n\tinet 192.168.1.4 netmask 0xffffff00 broadcast 192.168.1.255\nbridge0: flags=8863<UP> mtu 1500\n\tmember: en1 flags=3<LEARNING>\nbridge100: flags=8a63<UP> mtu 1500\n\tinet 192.168.64.1 netmask 0xffffff00 broadcast 192.168.64.255\n\tinet6 fe80::1%bridge100 prefixlen 64\n\tmember: vmenet0 flags=20003<LEARNING>\n\t        ifmaxaddr 0 port 23\nbridge101: flags=8a63<UP> mtu 1500\n\tinet 192.168.2.1 netmask 0xffffff00\n\tmember: ap1 flags=3<LEARNING>\n";

    #[test]
    fn finds_container_networks_and_leaves_internet_sharing_alone() {
        let n = networks(IFCONFIG);
        assert_eq!(n, [Network { gateway: Ipv4Addr::new(192, 168, 64, 1), bits: 24 }]);
        let tls = "rdr pass inet proto tcp from 192.168.64.0/24 to ! 192.168.64.0/24 port 443 -> 192.168.64.1 port 18443\n";
        assert_eq!(n[0].rules(&BTreeSet::new()), tls);
        assert_eq!(n[0].rules(&[80].into()), format!("{tls}{}", tls.replace("port 443", "port 80").replace("18443", "18480")));
        assert!(n[0].contains("192.168.64.77".parse().unwrap()) && !n[0].contains("192.168.65.77".parse().unwrap()));
    }

    #[tokio::test]
    async fn a_network_is_checked_until_it_is_known_to_be_of_another_machine() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
        let told = || store.state(machines::STATE).unwrap().unwrap_or_default();
        let net = |last| Network::new(Ipv4Addr::new(192, 168, last, 1), 24);
        let mut m = Machines::new(store.clone());
        assert_eq!((m.without(vec![net(64), net(65)]), told()), (vec![net(64), net(65)], String::new()));
        m.next = Some(tokio::spawn(async move { Judged { others: vec![net(65)], open: false } }));
        m.judged().await;
        assert_eq!((m.without(vec![net(64), net(65)]), told()), (vec![net(64)], "1".into()));
        assert!(m.next.is_none(), "nothing new to ask");
        // A new one is checked at first, and the known one stays out.
        assert_eq!(m.without(vec![net(64), net(65), net(66)]), [net(64), net(66)]);
        assert!(m.next.is_some());
        // Once it is gone, nothing is remembered about its addresses.
        assert_eq!((m.without(vec![net(64)]), told()), (vec![net(64)], String::new()));
        assert_eq!(m.without(vec![net(64), net(65)]), [net(64), net(65)]);
        m.next = Some(tokio::spawn(async { panic!("on purpose") }));
        m.judged().await;
        assert_eq!(m.without(vec![net(64), net(65)]), [net(64), net(65)], "no answer changes nothing");
    }

    #[test]
    fn finds_where_a_connection_was_going() {
        let states = "ALL tcp 192.168.64.1:18443 <- 1.1.1.1:443 <- 192.168.64.5:53422       ESTABLISHED:ESTABLISHED\nALL tcp 192.168.64.1:18443 <- 9.9.9.9:443 <- 192.168.64.5:5342       ESTABLISHED:ESTABLISHED\n";
        assert_eq!(find_destination(states, "192.168.64.5:5342".parse().unwrap()), Some("9.9.9.9:443".parse().unwrap()));
        assert_eq!(find_destination(states, "192.168.64.6:5342".parse().unwrap()), None);
        let plain = "ALL tcp 192.168.64.1:18480 <- 9.9.9.9:8081 <- 192.168.64.5:5342       ESTABLISHED:ESTABLISHED\n";
        assert_eq!(find_destination(plain, "192.168.64.5:5342".parse().unwrap()), Some("9.9.9.9:8081".parse().unwrap()));
    }

    #[test]
    fn a_container_belongs_to_the_folder_mounted_into_it() {
        let list = serde_json::json!([{"configuration": {"mounts": [
            {"source": "/Library/GuardianShield/trust", "type": {"virtiofs": {}}}, {"source": "/nowhere/app", "type": {"virtiofs": {}}}
        ]}, "status": {"networks": [{"ipv4Address": "192.168.64.5/24"}]}}]);
        assert_eq!(mounts(&list).get(&"192.168.64.5".parse().unwrap()).map(String::as_str), Some("/nowhere/app"));
    }

    #[tokio::test]
    async fn a_name_never_leads_back_to_this_mac_or_its_network() {
        for ip in ["1.1.1.1", "100.128.0.1", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "0.0.0.0",
            "10.0.0.1",
            "192.168.64.1",
            "172.20.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        assert!(public("localhost", 443).await.is_none());
    }
}

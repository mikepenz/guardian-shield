//! Installs, updates and removes the background service. Needs root.

use crate::{ADDED, CERTIFICATE, FOLDER, HELD, ROOT, stand_in};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use std::{
    ffi::{CStr, OsStr},
    fs,
    io::{self, Read as _},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const LABEL: &str = "com.mikepenz.guardianshield.daemon";
/// The name of the entries in the System keychain that hold the logins of mirrors.
pub const MIRROR_LOGIN: &str = "Guardian Shield mirror";
/// The name of the entry with the person's key for the model that looks at unusual file openings.
pub const MODEL_KEY: &str = "Guardian Shield model key";
/// The program that says which program opens a file. It is a bundle of its own, since only such a one can carry the
/// permission of Apple for it. Only builds with that permission have it.
pub const WATCHER: &str = "Guardian Watch.app";
const WATCHER_ID: &str = "com.mikepenz.guardianshield.security";
const KEYCHAIN: &str = "/Library/Keychains/System.keychain";
pub const APP: &str = "/Applications/Guardian Shield.app";
/// Our programs, and the names they are signed with. The network extension has the same rule for the service, and lets
/// only that one reach the registries directly.
const PROGRAMS: [(&str, &str); 2] = [("guardiand", LABEL), ("guardian", "com.mikepenz.guardianshield.cli")];

fn signed(identifier: &str) -> String {
    format!(
        "=anchor apple generic and identifier \"{identifier}\" and certificate leaf[subject.OU] = \"6H5PB3KS9X\" and !(entitlement[\"com.apple.security.get-task-allow\"] exists)"
    )
}

/// A shell script that runs `guardian` for an administrator. Arguments: a folder only root can use, the folder with our
/// programs, and what to run. Any program of the person can change the app, so the programs are first copied to where
/// none can, then checked there, and only then started.
pub fn run_checked() -> String {
    let each: String = PROGRAMS
        .iter()
        .map(|(name, id)| {
            format!("/bin/cp \"$from/{name}\" \"$d/{name}\"\n/usr/bin/codesign --verify --strict -R '{}' \"$d/{name}\" 2>/dev/null || {{ echo '{name} is not signed by us. Nothing was changed.' >&2; exit 1; }}\n", signed(id))
        })
        .collect();
    let watcher = format!(
        "w=\"$from/../Helpers/{WATCHER}\"\nif [ -d \"$w\" ]; then\n/bin/cp -R \"$w\" \"$d/\"\n/usr/bin/codesign --verify --deep --strict -R '{}' \"$d/{WATCHER}\" 2>/dev/null || {{ echo '{WATCHER} is not signed by us. Nothing was changed.' >&2; exit 1; }}\nfi\n",
        signed(WATCHER_ID)
    );
    format!(
        "set -e\nd=$(/usr/bin/mktemp -d \"$1/guardian.XXXXXXXX\")\ntrap '/bin/rm -rf \"$d\"' EXIT\nfrom=$2\nshift 2\n{each}{watcher}\"$d/guardian\" \"$@\"\n"
    )
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const INSTALL: &[&str] = &[
    "check that guardiand and guardian are signed by us",
    "copy guardiand and guardian to /Library/GuardianShield/bin",
    "send HTTPS connections of containers to the service, which passes on everything but registries unread",
    "start the service now and with every start of the Mac",
    "trust its certificate for TLS on this Mac; it can only vouch for package registries",
];
pub const REMOVE: &[&str] = &[
    "stop the network extension, so registries are reached directly again",
    "remove our settings from Gradle, Maven, Node and uv, and the skill from coding agents",
    "take back what sends the tools of everyone on this Mac to our server, if that mode is on",
    "stop the service and delete /Library/GuardianShield, with its history, approvals and the logins of mirrors",
    "no longer trust the certificate",
];

/// What `guardian service mode` says it will do, before it has the rights to.
pub const WITHOUT_CERTIFICATE: &[&str] = &[
    "start a server for npm, pip, Cargo, Maven and Gradle on this Mac only, on a port that is kept",
    "no longer let macOS trust our certificate",
    "send your npm, pip, Cargo, Maven and Gradle (without HTTPS also Go) to that server, and close their own connections to the registries",
    "close the connections of other tools to registries until you let them download directly",
    "stop checking repositories that you added",
];
pub const WITH_CERTIFICATE: &[&str] = &[
    "let macOS trust our certificate again, which can only vouch for package registries",
    "take back what sends tools to the server on this Mac, for everyone, and stop it",
];

pub fn is_root() -> bool {
    // SAFETY: this call has no conditions.
    unsafe { libc::geteuid() == 0 }
}

fn plist_path() -> PathBuf {
    Path::new("/Library/LaunchDaemons").join(format!("{LABEL}.plist"))
}

/// What a person is told before choosing the server on this Mac without HTTPS. The app and the command line say the same.
pub const WITHOUT_HTTPS: &str =
    "WARNING: without HTTPS, tools cannot tell who answers. Whatever gets the port while the service is gone can hand them any package.";

/// The mode without a certificate that macOS trusts: tools are told to ask a server on this Mac.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Served {
    /// Over HTTPS, with a certificate that only the tools are told about. Without, anything on this Mac can stand in.
    pub tls: bool,
    /// Chosen once and kept, since the settings of the tools name it.
    pub port: u16,
}

impl Served {
    /// What the tools are told.
    pub fn address(self) -> String {
        format!("{}://127.0.0.1:{}", if self.tls { "https" } else { "http" }, self.port)
    }
}

/// Above these, macOS hands out ports for outgoing connections.
const PORTS: std::ops::RangeInclusive<u16> = 20000..=48999;
/// The name that the service asks for its sockets with.
const SOCKETS: &str = "Local";

/// Whether nothing on this Mac has the port. Also one that listens for the whole network would get some of its own.
fn is_free(port: u16) -> bool {
    let addresses = [IpAddr::from(Ipv4Addr::LOCALHOST), IpAddr::from(Ipv6Addr::LOCALHOST)];
    addresses.iter().all(|a| {
        let at = SocketAddr::new(*a, port);
        TcpStream::connect_timeout(&at, Duration::from_millis(200)).is_err() && TcpListener::bind(at).is_ok()
    })
}

fn choose_port() -> Result<u16> {
    let mut random = fs::File::open("/dev/urandom")?;
    let count = PORTS.end() - PORTS.start() + 1;
    for _ in 0..100 {
        let mut bytes = [0; 2];
        random.read_exact(&mut bytes)?;
        let port = PORTS.start() + u16::from_le_bytes(bytes) % count;
        if is_free(port) {
            return Ok(port);
        }
    }
    Err("no free port was found".into())
}

/// The mode that is installed. Everyone can read the description of the service.
pub fn served() -> Option<Served> {
    served_in(&fs::read_to_string(plist_path()).ok()?)
}

fn served_in(plist: &str) -> Option<Served> {
    let after = |mark: &str| Some(plist.split_once(mark)?.1.split_once('<')?.0);
    let how = after("<string>--local</string>\n\t\t<string>")?;
    let port = after("<key>SockServiceName</key><string>")?.parse().ok()?;
    Some(Served { tls: how != "plain", port })
}

fn plist(served: Option<Served>) -> String {
    let mut arguments = vec![
        format!("{FOLDER}/bin/guardiand"),
        "--data".into(),
        FOLDER.into(),
        "--extension".into(),
        format!("{FOLDER}/extension.sock"),
        "--containers".into(),
    ];
    // macOS holds these ports also while the service is not running, so that nothing else can take them. Only on the
    // addresses of this Mac itself: beside `0.0.0.0`, another program could still get `127.0.0.1`.
    let sockets = served.map_or_else(String::new, |s| {
        arguments.extend(["--local".into(), if s.tls { "tls" } else { "plain" }.into()]);
        let each: String = [("127.0.0.1", "IPv4"), ("::1", "IPv6")]
            .iter()
            .map(|(address, family)| {
                format!("\t\t<dict><key>SockNodeName</key><string>{address}</string><key>SockServiceName</key><string>{}</string><key>SockFamily</key><string>{family}</string></dict>\n", s.port)
            })
            .collect();
        format!("\t<key>Sockets</key><dict><key>{SOCKETS}</key><array>\n{each}\t</array></dict>\n\
                 \t<key>SoftResourceLimits</key><dict><key>NumberOfFiles</key><integer>4096</integer></dict>\n")
    });
    let arguments: String = arguments.iter().map(|a| format!("\t\t<string>{a}</string>\n")).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\t<key>Label</key><string>{LABEL}</string>\n\t<key>ProgramArguments</key><array>\n{arguments}\t</array>\n\
         \t<key>RunAtLoad</key><true/>\n\t<key>KeepAlive</key><true/>\n{sockets}\
         \t<key>StandardOutPath</key><string>{FOLDER}/guardiand.log</string>\n\t<key>StandardErrorPath</key><string>{FOLDER}/guardiand.log</string>\n</dict></plist>\n"
    )
}

/// Runs a tool of macOS and returns its output. All are called by their full path, since root must not search for them.
fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<String> {
    let out = Command::new(program).args(args).output()?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(format!("{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim()).into())
}

/// Runs one command in the app, without its windows, and waits for the end.
pub fn run_app(command: &str) -> Result<()> {
    let file = std::env::temp_dir().join(format!("guardian-{}", std::process::id()));
    fs::OpenOptions::new().write(true).create_new(true).open(&file)?;
    let ran = Command::new("/usr/bin/open").args(["-W", "-n", "--stdout"]).arg(&file).args([APP, "--args", command]).status();
    let answer = fs::read_to_string(&file).unwrap_or_default();
    let _ = fs::remove_file(&file);
    ran?;
    // `open` does not pass on whether the app was successful.
    match answer.lines().last() {
        Some("ok") => Ok(()),
        Some(why) => Err(why.into()),
        None => Err("Guardian Shield did not answer".into()),
    }
}

/// Where every terminal finds programs.
const LINK: &str = "/usr/local/bin/guardian";

pub fn is_linked() -> bool {
    fs::read_link(LINK).is_ok_and(|to| to == Path::new(FOLDER).join("bin/guardian"))
}

/// Makes `guardian` available in every terminal, or takes that back. Never touches a program of someone else.
pub fn link(on: bool) -> Result<()> {
    if is_linked() {
        return if on { Ok(()) } else { Ok(fs::remove_file(LINK)?) };
    }
    if !on {
        return Ok(());
    }
    if fs::symlink_metadata(LINK).is_ok() {
        return Err(format!("{LINK} exists already and is not ours").into());
    }
    fs::create_dir_all("/usr/local/bin")?;
    Ok(std::os::unix::fs::symlink(Path::new(FOLDER).join("bin/guardian"), LINK)?)
}

fn target() -> String {
    format!("system/{LABEL}")
}

pub fn is_installed() -> bool {
    plist_path().exists() || Path::new(FOLDER).exists()
}

pub fn is_running() -> bool {
    run("/bin/launchctl", &["print", &target()]).is_ok_and(|o| o.contains("state = running"))
}

fn stop() -> Result<()> {
    let _ = run("/bin/launchctl", &["bootout", &target()]);
    // It answers before the service has really ended.
    wait(|| run("/bin/launchctl", &["print", &target()]).is_err()).then_some(()).ok_or_else(|| "the service does not stop".into())
}

/// Ends the service and lets macOS keep its job, with the sockets.
fn end() -> Result<()> {
    let running = || {
        run("/bin/launchctl", &["print", &target()])
            .ok()
            .and_then(|o| o.lines().find_map(|l| l.trim().strip_prefix("pid = ")?.parse::<u32>().ok()))
    };
    let Some(before) = running() else { return Ok(()) };
    let _ = run("/bin/launchctl", &["kill", "SIGTERM", &target()]);
    wait(|| running() != Some(before)).then_some(()).ok_or_else(|| "the service does not stop".into())
}

fn is_loaded() -> bool {
    run("/bin/launchctl", &["print", &target()]).is_ok()
}

fn wait(done: impl Fn() -> bool) -> bool {
    (0..150).any(|_| {
        done() || {
            std::thread::sleep(Duration::from_millis(100));
            false
        }
    })
}

/// Only root may be able to change what root runs.
fn folder(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        fs::DirBuilder::new().mode(0o755).create(path)?;
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
        return Err(format!("{} is not a folder that only root can change", path.display()).into());
    }
    Ok(())
}

/// The certificate for the public registries. A service from before had it in the file that tools read.
fn certificate() -> PathBuf {
    let own = Path::new(FOLDER).join(ROOT);
    if own.exists() { own } else { Path::new(FOLDER).join(CERTIFICATE) }
}
/// The certificate for repositories that a person added, if there are any.
pub fn added() -> PathBuf {
    Path::new(FOLDER).join(ADDED).join(ROOT)
}
/// The next one of these, which nobody trusts yet.
pub fn prepared() -> PathBuf {
    Path::new(FOLDER).join(format!("{ADDED}.next")).join(ROOT)
}
/// Every certificate that a person was asked to trust.
pub fn certificates() -> Vec<PathBuf> {
    [certificate(), added()].into_iter().filter(|c| c.exists()).collect()
}

/// Whether macOS trusts the certificate for TLS.
pub fn is_trusted() -> bool {
    trusts(&certificate())
}
pub fn trusts(certificate: &Path) -> bool {
    fingerprint(certificate).is_some_and(|hash| knows(&hash).unwrap_or(false))
}

/// Every certificate that macOS was told to trust for all users: its fingerprint, and whether it is one of ours. `with`
/// gets the file it was read from.
fn trusted<T>(with: impl FnOnce(&Path, Vec<(String, bool)>) -> Result<T>) -> Result<T> {
    let dir = run("/usr/bin/mktemp", &["-d", "-t", "guardian"])?;
    let file = Path::new(dir.trim()).join("trust.plist");
    let done = (|| {
        let list = match run("/usr/bin/security", &["trust-settings-export".as_ref(), "-d".as_ref(), file.as_os_str()]) {
            Ok(_) => run("/usr/bin/plutil", &["-extract".as_ref(), "trustList".as_ref(), "raw".as_ref(), file.as_os_str()])?,
            // That is an error as well.
            Err(e) if e.to_string().contains("No Trust Settings") => String::new(),
            Err(e) => return Err(e),
        };
        let ours = |hash: &str| {
            let issuer = run(
                "/usr/bin/plutil",
                &["-extract".as_ref(), format!("trustList.{hash}.issuerName").as_ref(), "raw".as_ref(), file.as_os_str()],
            );
            is_our_name(&BASE64_STANDARD.decode(issuer.unwrap_or_default().trim()).unwrap_or_default())
        };
        with(&file, list.lines().map(|h| (h.to_owned(), ours(h))).collect())
    })();
    let _ = fs::remove_dir_all(dir.trim());
    done
}

/// Whether a certificate was made by the service, for the public registries or for added repositories.
fn is_our_name(issuer: &[u8]) -> bool {
    let has = |part: &[u8]| issuer.windows(part.len()).any(|w| w == part);
    has(b"Guardian Shield") && has(b"(this Mac only)")
}

fn knows(hash: &str) -> Result<bool> {
    trusted(|_, all| Ok(all.iter().any(|(h, _)| h == hash)))
}

/// Takes back the trust in every certificate of ours but these, in the name of the person who runs this. macOS asks once,
/// and only if there is something to take back.
pub fn trust_only(keep: &[PathBuf]) -> Result<()> {
    // One that cannot be read would lose its trust.
    let keep: Vec<_> = keep.iter().map(|c| fingerprint(c).ok_or("a certificate cannot be read")).collect::<std::result::Result<_, _>>()?;
    let old = trusted(|file, all| {
        let old: Vec<_> = all.into_iter().filter(|(hash, ours)| *ours && !keep.contains(hash)).map(|(hash, _)| hash).collect();
        for hash in &old {
            run("/usr/bin/plutil", &["-remove".as_ref(), format!("trustList.{hash}").as_ref(), file.as_os_str()])?;
        }
        if !old.is_empty() {
            run("/usr/bin/security", &["trust-settings-import".as_ref(), "-d".as_ref(), file.as_os_str()])?;
        }
        Ok(old)
    })?;
    for hash in old {
        // Not there is fine too.
        let _ = run("/usr/bin/security", &["delete-certificate", "-Z", &hash]);
    }
    Ok(())
}

/// Trusts it in the name of the person who runs this. macOS shows its own window for that, which root cannot open.
pub fn trust() -> Result<()> {
    trust_in(&certificate())
}
pub fn trust_in(certificate: &Path) -> Result<()> {
    let args = ["add-trusted-cert", "-d", "-r", "trustRoot", "-p", "ssl"].map(OsStr::new);
    run("/usr/bin/security", &[&args[..], &[certificate.as_os_str()]].concat()).map(drop)
}

/// Installs the programs next to the running one, or updates to them. What the service knows is kept, and the mode.
/// The app trusts the certificate afterwards, since macOS refuses that behind its password window.
pub fn install(trust: bool) -> Result<()> {
    set_up(trust, served())
}

/// Switches between the certificate that macOS trusts, `None`, and the server on this Mac. The settings of the tools
/// have to follow, which the person does.
pub fn switch(to: Option<bool>) -> Result<Option<Served>> {
    let before = served();
    let served = match to {
        Some(tls) => Some(Served { tls, port: before.map_or_else(choose_port, |s| Ok(s.port))? }),
        None => None,
    };
    // While the port is still ours: a setting that stays would send a tool to whoever takes it next. Whatever fails
    // after this leaves tools without it, which the next try does not have to know about.
    if served.is_none() {
        leave_everyone(before)?;
    }
    set_up(served.is_none(), served)?;
    let Some(now) = served else { return Ok(None) };
    // Nothing of ours is trusted by macOS in this mode.
    let hashes: Vec<_> = certificates().iter().filter_map(|c| fingerprint(c)).collect();
    untrust();
    forget(&hashes);
    // The settings of whoever switches follow at once.
    let Some(person) = caller() else {
        println!("Run `guardian setup --apply` to change the settings of your tools.");
        return Ok(Some(now));
    };
    if !run_as(&person, &apply_arguments(before.map(|s| s.port)))? {
        return Err("switched, but the settings of your tools could not be changed: run `guardian setup --apply`".into());
    }
    Ok(Some(now))
}

/// Says which port tools were told until just now. It is one word: the command line tool reads any other as a command.
pub const WAS: &str = "--was=";

/// What changes a person's settings after a switch to the server on this Mac.
pub fn apply_arguments(was: Option<u16>) -> Vec<String> {
    let always = ["setup", "--apply", "--server"].map(String::from);
    always.into_iter().chain(was.map(|port| format!("{WAS}{port}"))).collect()
}

/// What takes back the settings that send a person's tools to the server at `port`.
pub fn leave_arguments(port: u16) -> Vec<String> {
    vec!["setup".into(), "--leave".into(), format!("{WAS}{port}")]
}

/// Longer than changing a few small files takes. A person can stop their own program, or give it a file that never ends.
const PERSON_PATIENCE: Duration = Duration::from_secs(60);

/// Runs our command line tool as a person: these are their files, which root must not write.
fn run_as((uid, gid, home): &(u32, u32, PathBuf), args: &[String]) -> Result<bool> {
    let program = Path::new(FOLDER).join("bin/guardian");
    let mut command = Command::new(program);
    command.args(args).uid(*uid).gid(*gid).env_clear().env("HOME", home).env("SHELL", shell_of(*uid)).stdin(Stdio::null());
    let mut running = command.spawn()?;
    let end = std::time::Instant::now() + PERSON_PATIENCE;
    while std::time::Instant::now() < end {
        if let Some(status) = running.try_wait()? {
            return Ok(status.success());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = running.kill();
    let _ = running.wait();
    Ok(false)
}

/// The shell of a person, which decides what profile their settings go into.
fn shell_of(uid: u32) -> String {
    // SAFETY: the result is read before any other call could change it, and this program has one thread.
    unsafe {
        let person = libc::getpwuid(uid);
        if person.is_null() || (*person).pw_shell.is_null() {
            return "/bin/zsh".into();
        }
        CStr::from_ptr((*person).pw_shell).to_string_lossy().into_owned()
    }
}

/// Everyone with a home folder on this Mac, and whoever runs this.
fn people() -> Vec<(u32, u32, PathBuf)> {
    let homes = fs::read_dir("/Users").into_iter().flatten().filter_map(|home| {
        let home = home.ok()?.path();
        let owner = fs::symlink_metadata(&home).ok()?;
        // People's accounts start here.
        (owner.is_dir() && owner.uid() >= 501).then(|| (owner.uid(), owner.gid(), home))
    });
    let mut all: Vec<_> = homes.collect();
    all.extend(caller().filter(|c| !all.iter().any(|p| p.0 == c.0)));
    all
}

/// Takes back what sends tools to the server, whose port anyone could take once it is gone.
fn leave_everyone(before: Option<Served>) -> Result<()> {
    let Some(before) = before else { return Ok(()) };
    let port = before.port;
    for person in people() {
        if !run_as(&person, &leave_arguments(port)).unwrap_or(false) {
            println!("The settings in {} could not be restored: `guardian setup --leave {WAS}{port}` there.", person.2.display());
        }
    }
    Ok(())
}

/// Takes back the trust in our certificates for everyone on this Mac.
fn untrust() {
    for (certificate, hash) in certificates().into_iter().chain([prepared()]).filter_map(|c| fingerprint(&c).map(|h| (c, h))) {
        let _ = run("/usr/bin/security", &["remove-trusted-cert".as_ref(), "-d".as_ref(), certificate.as_os_str()]);
        let _ = run("/usr/bin/security", &["delete-certificate", "-Z", &hash, KEYCHAIN]);
    }
}

/// Takes certificates out of the keychain of the person, where the app puts them.
fn forget(hashes: &[String]) {
    if let Some((uid, gid, home)) = caller() {
        for hash in hashes {
            let _ =
                Command::new("/usr/bin/security").args(["delete-certificate", "-Z", hash]).uid(uid).gid(gid).env("HOME", &home).output();
        }
    }
}

fn set_up(trust: bool, served: Option<Served>) -> Result<()> {
    let source = std::env::current_exe()?.canonicalize()?;
    let source = source.parent().ok_or("no folder")?;
    let bin = Path::new(FOLDER).join("bin");
    folder(Path::new(FOLDER))?;
    folder(&bin)?;
    let new = |name: &str| bin.join(format!("{name}.new"));
    for name in ["guardiand", "guardian"] {
        let _ = fs::remove_file(new(name));
        fs::copy(source.join(name), new(name)).map_err(|e| format!("{name} is not next to this program: {e}"))?;
        std::os::unix::fs::chown(new(name), Some(0), Some(0))?;
        fs::set_permissions(new(name), fs::Permissions::from_mode(0o755))?;
    }
    // The copy is checked, which nobody else can change anymore. Until here the old service still runs.
    for (name, identifier) in PROGRAMS {
        let check = Command::new("/usr/bin/codesign").args(["--verify", "--strict", "-R", &signed(identifier)]).arg(new(name)).output()?;
        if !check.status.success() {
            PROGRAMS.iter().for_each(|(n, _)| drop(fs::remove_file(new(n))));
            return Err(format!("{name} is not signed by us. Nothing was changed.").into());
        }
    }
    let watcher = new_watcher(source, &bin)?;
    let before = certificate();
    let old = fs::read(&before).ok().zip(fingerprint(&before));
    let description = plist(served);
    // With the server on this Mac, giving up the job would free its port for a moment. It stays when nothing about it
    // changes and the service said that it got the port on both addresses. Otherwise only the job anew binds it.
    let keep = served.is_some_and(|s| fs::read_to_string(Path::new(FOLDER).join(HELD)).is_ok_and(|p| p.trim() == s.port.to_string()))
        && is_loaded()
        && fs::read_to_string(plist_path()).is_ok_and(|old| old == description);
    if !keep {
        stop()?;
    }
    for name in ["guardiand", "guardian"] {
        fs::rename(new(name), bin.join(name))?;
    }
    // The old one goes also when this build has none, so that a service never starts a watcher it did not come with.
    let _ = fs::remove_dir_all(bin.join(WATCHER));
    if let Some(copy) = watcher {
        fs::rename(copy, bin.join(WATCHER))?;
    }
    // Nobody gets to it before a person puts this folder into the search path.
    let commands = Path::new(FOLDER).join(stand_in::COMMANDS);
    folder(&commands)?;
    let _ = fs::remove_file(commands.join(stand_in::NAME));
    std::os::unix::fs::symlink("../bin/guardian", commands.join(stand_in::NAME))?;
    let temp = plist_path().with_extension("new");
    fs::write(&temp, description)?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))?;
    fs::rename(&temp, plist_path())?;
    let socket = Path::new(FOLDER).join("control.sock");
    // It names packages and projects. Made by macOS, everyone could read it.
    let log = Path::new(FOLDER).join("guardiand.log");
    fs::OpenOptions::new().create(true).append(true).open(&log)?.set_permissions(fs::Permissions::from_mode(0o600))?;
    // Removed before the old service ends, since macOS can start the new one at once.
    let _ = fs::remove_file(&socket);
    if keep {
        end()?;
        run("/bin/launchctl", &["kickstart", &target()])?;
    } else {
        run("/bin/launchctl", &["bootstrap".as_ref(), "system".as_ref(), plist_path().as_os_str()])?;
    }
    if !wait(|| socket.exists()) {
        return Err(format!("the service did not start, see {FOLDER}/guardiand.log").into());
    }
    let certificate = certificate();
    let current = fs::read(&certificate)?;
    if let Some((bytes, hash)) = old
        && bytes != current
    {
        // Taking back the trust as well would open a window of macOS, which nobody can see from here. The app does that.
        let _ = run("/usr/bin/security", &["delete-certificate", "-Z", &hash, KEYCHAIN]);
    }
    if trust && served.is_none() && !is_trusted() {
        let args = ["add-trusted-cert", "-d", "-r", "trustRoot", "-p", "ssl", "-k", KEYCHAIN].map(OsStr::new);
        run("/usr/bin/security", &[&args[..], &[certificate.as_os_str()]].concat())?;
    }
    Ok(())
}

/// Copies the watcher of this build beside the old one and checks the copy, if the build has one: next to the program
/// (the checked copy of [`run_checked`]) or where it lies in the app.
fn new_watcher(source: &Path, bin: &Path) -> Result<Option<PathBuf>> {
    let found = [source.join(WATCHER), source.join("../Helpers").join(WATCHER)].into_iter().find(|w| w.is_dir());
    let Some(from) = found else { return Ok(None) };
    let copy = bin.join(format!("{WATCHER}.new"));
    let _ = fs::remove_dir_all(&copy);
    run("/bin/cp", &["-R".as_ref(), from.as_os_str(), copy.as_os_str()])?;
    run("/usr/sbin/chown", &["-R".as_ref(), "root:wheel".as_ref(), copy.as_os_str()])?;
    run("/bin/chmod", &["-R".as_ref(), "go-w".as_ref(), copy.as_os_str()])?;
    let requirement = signed(WATCHER_ID);
    let check = ["--verify", "--deep", "--strict", "-R"].map(OsStr::new);
    if let Err(e) = run("/usr/bin/codesign", &[&check[..], &[requirement.as_ref(), copy.as_os_str()]].concat()) {
        let _ = fs::remove_dir_all(&copy);
        return Err(format!("{WATCHER} is not signed by us. Nothing was changed: {e}").into());
    }
    Ok(Some(copy))
}

fn fingerprint(certificate: &Path) -> Option<String> {
    let args = ["x509".as_ref(), "-noout".as_ref(), "-fingerprint".as_ref(), "-sha1".as_ref(), "-in".as_ref(), certificate.as_os_str()];
    Some(run("/usr/bin/openssl", &args).ok()?.trim().rsplit('=').next()?.replace(':', ""))
}

/// Takes everything back, in the order that never leaves a tool pointing at something that is gone.
pub fn remove() -> Result<()> {
    if let Some((uid, gid, home)) = caller() {
        let person = |program: &Path, args: &[&str]| {
            // Not as root: these are files and settings of the person.
            Command::new(program).args(args).uid(uid).gid(gid).env("HOME", &home).stdin(Stdio::null()).status()
        };
        // While the extension runs without the service, no registry can be reached at all.
        if Path::new(APP).exists() && !person(&std::env::current_exe()?, &["off"])?.success() {
            return Err("the network extension was not stopped, so nothing was removed".into());
        }
        if !person(&std::env::current_exe()?, &["setup", "--undo"])?.success() {
            return Err("the settings of your tools could not be restored, so nothing else was removed".into());
        }
        let _ = person(&std::env::current_exe()?, &["skill", "remove"]);
    } else {
        return Err("run this with sudo from your own account, so the settings of your tools can be restored".into());
    }
    let hashes: Vec<_> = certificates().iter().chain(&[prepared()]).filter_map(|c| fingerprint(c)).collect();
    remove_system()?;
    // The app puts it into the keychain of the person.
    forget(&hashes);
    Ok(())
}

/// The part that needs root. The caller has stopped the extension and restored the tools before.
pub fn remove_system() -> Result<()> {
    // While our programs are still there.
    leave_everyone(served())?;
    stop()?;
    link(false)?;
    // One for each mirror with a login. Without one left, this fails.
    for name in [MIRROR_LOGIN, MODEL_KEY] {
        for _ in 0..100 {
            if run("/usr/bin/security", &["delete-generic-password", "-s", name, KEYCHAIN]).is_err() {
                break;
            }
        }
    }
    untrust();
    for gone in [fs::remove_file(plist_path()), fs::remove_dir_all(FOLDER)] {
        if let Err(e) = gone
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e.into());
        }
    }
    Ok(())
}

/// Who called sudo.
fn caller() -> Option<(u32, u32, PathBuf)> {
    let uid: u32 = std::env::var("SUDO_UID").ok()?.parse().ok().filter(|u| *u != 0)?;
    // SAFETY: the result is read before any other call could change it, and this program has one thread.
    unsafe {
        let person = libc::getpwuid(uid);
        if person.is_null() {
            return None;
        }
        let home = CStr::from_ptr((*person).pw_dir).to_string_lossy().into_owned();
        Some((uid, (*person).pw_gid, home.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_certificates_lose_their_trust() {
        assert!(is_our_name(b"0*1(0&\x06\x03U\x04\x03\x0c\x1fGuardian Shield (this Mac only)"));
        assert!(is_our_name(b"Guardian Shield added repositories (this Mac only)"));
        for other in [&b""[..], b"mkcert development CA", b"Guardian Shield", b"Company (this Mac only)"] {
            assert!(!is_our_name(other));
        }
    }

    #[test]
    fn a_changed_program_never_runs_as_administrator() {
        let (safe, from) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mark = from.path().join("it ran");
        for (name, _) in PROGRAMS {
            fs::write(from.path().join(name), format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
            fs::set_permissions(from.path().join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let out =
            Command::new("/bin/sh").args(["-c", &run_checked(), "sh"]).args([safe.path(), from.path()]).arg("service").output().unwrap();
        assert!(!out.status.success() && !mark.exists());
        assert!(String::from_utf8_lossy(&out.stderr).contains("not signed by us"));
        assert_eq!(fs::read_dir(safe.path()).unwrap().count(), 0, "nothing is left behind");
    }

    #[test]
    fn the_service_description_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.plist");
        let read = |key: &str| run("/usr/bin/plutil", &["-extract".as_ref(), key.as_ref(), "raw".as_ref(), file.as_os_str()]);
        for served in [None, Some(Served { tls: true, port: 31999 }), Some(Served { tls: false, port: 20000 })] {
            fs::write(&file, plist(served)).unwrap();
            run("/usr/bin/plutil", &["-lint".as_ref(), file.as_os_str()]).unwrap();
            assert_eq!(read("ProgramArguments.0").unwrap().trim(), "/Library/GuardianShield/bin/guardiand");
            assert_eq!(served_in(&plist(served)), served, "an update reads back what was installed");
            let Some(s) = served else {
                assert!(read("Sockets").is_err());
                continue;
            };
            for (i, address) in ["127.0.0.1", "::1"].iter().enumerate() {
                assert_eq!(read(&format!("Sockets.{SOCKETS}.{i}.SockNodeName")).unwrap().trim(), *address);
                assert_eq!(read(&format!("Sockets.{SOCKETS}.{i}.SockServiceName")).unwrap().trim(), s.port.to_string());
            }
        }
    }

    #[test]
    fn a_port_that_something_listens_on_is_not_taken() {
        for address in ["127.0.0.1:0", "[::1]:0", "0.0.0.0:0"] {
            let other = TcpListener::bind(address).unwrap();
            assert!(!is_free(other.local_addr().unwrap().port()), "{address}");
        }
        let port = choose_port().unwrap();
        assert!(PORTS.contains(&port) && is_free(port));
    }

    #[test]
    fn root_only_uses_folders_that_only_root_can_change() {
        let dir = tempfile::tempdir().unwrap();
        assert!(folder(dir.path()).is_err(), "belongs to a user");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink("/Library", &link).unwrap();
        assert!(folder(&link).is_err());
    }
}

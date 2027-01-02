//! The Guardian Shield daemon. It decides about registry traffic that arrives in one of three ways: from the network
//! extension, redirected from containers, or through an explicit proxy for tests.

mod answers;
mod app;
mod commits;
mod containers;
mod control;
mod exceptions;
mod health;
mod local;
mod machines;
mod mirrors;
mod peer;
mod pin;
mod plain;
mod process;
mod repositories;
mod shown;
mod sni;

use guardian_core::{Store, store::Event};
use guardian_proxy::{
    Authority, Engine, Error, Origin, Upstream, server,
    server::Rewind,
    sync::{Kind, Sync},
};
use repositories::Repositories;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
};

#[global_allocator]
static ALLOCATOR: guardian_proxy::allocator::Allocator = guardian_proxy::allocator::Allocator;

/// In the data folder.
const LOG: &str = "service.log";
/// The group of the administrators of a Mac.
const ADMIN: u32 = 80;

const USAGE: &str = "guardiand --data <folder> [--extension <socket>] [--containers] [--proxy <address>] [--offline]
        [--local tls|plain [--port <number>]]
guardiand import <database> <ecosystem> <archive>
guardiand import-list <database> <ecosystem> <file> <list>";

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command, database, eco, archive] = &args[..]
        && (command == "import" || command == "import-checksums")
    {
        let eco = guardian_registry::by_id(eco).ok_or("unknown ecosystem")?;
        let (store, file) = (Store::open(Path::new(database))?, Path::new(archive));
        if command == "import" {
            let (rows, bad) = store.import_advisories(eco, file)?;
            println!("{}: {rows} advisories, {bad} unreadable", eco.name());
        } else {
            println!("{}: {} checksums", eco.name(), store.import_listed(eco, file, guardian_proxy::now())?);
        }
        return Ok(());
    }
    if let [command, database, eco, file, key] = &args[..]
        && command == "import-list"
    {
        let eco = guardian_registry::by_id(eco).ok_or("unknown ecosystem")?;
        let list = eco.warning_lists().iter().find(|l| l.key == key).ok_or("unknown list")?;
        let records = Store::open(Path::new(database))?.import_warnings(eco, list, Path::new(file))?;
        println!("{}: {records} packages in the list {key}", eco.name());
        return Ok(());
    }
    let mut options = HashMap::new();
    let mut rest = args.into_iter();
    while let Some(a) = rest.next() {
        match a.strip_prefix("--") {
            Some(name @ ("offline" | "containers")) => drop(options.insert(name.to_owned(), String::new())),
            Some(name @ ("data" | "extension" | "proxy" | "local" | "port")) => {
                drop(options.insert(name.to_owned(), rest.next().ok_or(USAGE)?))
            }
            _ => return Err(USAGE.into()),
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
    runtime.block_on(run(options))?;
    // Everything is saved by now. Work that still waits for a server would panic if it were taken apart.
    std::process::exit(0)
}

async fn run(options: HashMap<String, String>) -> Result<(), Error> {
    let dir = PathBuf::from(options.get("data").ok_or(USAGE)?);
    fs::create_dir_all(&dir)?;
    // Tools read the certificates in here. The database is private: it knows every project.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    guardian_log::start(&dir.join(LOG))?;
    // Made by macOS, which lets everyone read it.
    let _ = fs::set_permissions(dir.join("guardiand.log"), fs::Permissions::from_mode(0o600));
    let database = dir.join("guardian.db");
    fs::OpenOptions::new().create(true).append(true).mode(0o600).open(&database)?;
    let store = Arc::new(Store::open(&database)?);
    let authority = Authority::open(&dir, "Guardian Shield", &server::hosts())?;
    if let Err(e) = commits::publish(&store) {
        guardian_log::warn!("the check before commits gets no list: {e}");
    }
    let upstream = Upstream::new()?;
    guardian_log::detailed(store.setting(app::DETAILED)?.is_some_and(|v| v != 0));
    let engine = Engine::new(store.clone(), upstream.clone());
    tokio::spawn(engine.clone().trim());
    let mirrors = Arc::new(mirrors::Mirrors::open(store.clone(), engine.clone(), Box::new(mirrors::Keychain::system()))?);
    let server = server::Server::new(engine.clone(), &authority);
    // While tools are told to ask a server on this Mac, their own connections to registries are closed.
    let served = match options.get("local").map(String::as_str) {
        None => None,
        Some(how @ ("tls" | "plain")) => Some(how == "tls"),
        Some(_) => return Err(USAGE.into()),
    };
    match served {
        Some(tls) => {
            let (sockets, port) = match options.get("port") {
                Some(port) => (local::bound(port.parse()?)?, port.parse().ok()),
                None => (local::held(), guardian_setup::service::served().map(|s| s.port)),
            };
            local::start(tls, sockets, port, engine, &dir, server.clone(), &store)?;
        }
        None => local::stopped(&dir, &store)?,
    }
    let repositories = Arc::new(repositories::Repositories::open(store.clone(), server.clone(), &dir, &authority.root_pem)?);

    let health = Arc::new(health::Health::new(store.clone(), dir.join(guardian_setup::CERTIFICATE)));
    if let Some(path) = options.get("extension") {
        let listener = bind(Path::new(path), false)?;
        tokio::spawn(accept_extension(listener, server.clone(), repositories.clone(), health.clone(), served.is_some()));
    }
    let filter = options.contains_key("containers").then(|| Arc::new(containers::Filter::new(&dir, store.clone())));
    if let Some(filter) = filter.clone() {
        let (server, projects, repositories) = (server.clone(), Arc::<containers::Projects>::default(), repositories.clone());
        tokio::spawn(containers::run(filter, repositories.plain(), move |listener, network, plain| {
            accept_containers(listener, network, server.clone(), projects.clone(), plain.then(|| repositories.clone()))
        }));
    }
    if let Some(address) = options.get("proxy") {
        tokio::spawn(server.proxy(TcpListener::bind(address).await?));
    }
    if options.contains_key("extension") {
        tokio::spawn(health.clone().run());
        tokio::spawn(health.clone().follow_extension());
    }
    let (tell, changes) = tokio::sync::watch::channel(());
    store.on_change(move || {
        let _ = tell.send(());
    });
    tokio::spawn(app::serve(bind(&dir.join("app.sock"), true)?, health.clone(), mirrors, repositories, changes));
    tokio::spawn(control::serve(bind(&dir.join("control.sock"), true)?, health));
    if !options.contains_key("offline") {
        // Only asks for what a person turned on.
        tokio::spawn(guardian_proxy::news::run(store.clone(), upstream.clone()));
        let sync = Sync { store: store.clone(), upstream, import: Box::new(import_elsewhere(dir.join("guardian.db"))) };
        tokio::spawn(sync.run(|alerts| {
            for a in alerts {
                guardian_log::warn!(
                    package = a.package,
                    version = a.version,
                    ecosystem = a.eco,
                    advisory = a.advisory,
                    malware = a.malware,
                    "a known problem in something that was downloaded"
                );
            }
        }));
    }
    guardian_log::info!(version = env!("CARGO_PKG_VERSION"), "ready");
    let _ = store.audit("start", concat!("version ", env!("CARGO_PKG_VERSION")));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    // Otherwise containers would be sent to a service that is gone.
    if let Some(f) = filter {
        f.off();
    }
    store.flush();
    let _ = store.audit("stop", "");
    guardian_log::info!("stopped");
    Ok(())
}

/// The certificates for tools: ours, and lists with the ones that macOS ships as well. Containers get only the folder,
/// so nothing else may be in there. `server` is the root of the server for tools on this Mac, which only programs on this
/// Mac need: Java reads one list, and has no other way to trust it.
fn write_trust(dir: &Path, own: &[&str], server: Option<&str>) -> Result<(), Error> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let mut bundle = fs::read("/etc/ssl/cert.pem")?;
    let own = own.join("\n");
    bundle.extend(format!("\n{own}").bytes());
    let java = |bundle: &[u8]| -> Result<Vec<u8>, Error> {
        let all = CertificateDer::pem_slice_iter(bundle).collect::<Result<Vec<_>, _>>()?;
        Ok(guardian_proxy::java::trust_store(&all))
    };
    let (inside, here) = (
        java(&bundle)?,
        match server {
            Some(root) => java(&[bundle.as_slice(), b"\n", root.as_bytes()].concat())?,
            None => java(&bundle)?,
        },
    );
    let folder = dir.join(guardian_setup::TRUST);
    fs::create_dir_all(&folder)?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
    let files = [
        (dir.join(guardian_setup::CERTIFICATE), own.as_bytes()),
        (dir.join(guardian_setup::JAVA), &here[..]),
        (folder.join(guardian_setup::JAVA), &inside),
        (folder.join(guardian_setup::CERTIFICATE), own.as_bytes()),
        (folder.join(guardian_setup::BUNDLE), &bundle),
    ];
    for (path, content) in files {
        if fs::read(&path).is_ok_and(|old| old == content) {
            continue;
        }
        // In one step, since a build can be reading it.
        let temp = path.with_extension("new");
        fs::write(&temp, content)?;
        fs::rename(temp, path)?;
    }
    Ok(())
}

/// Reading an archive needs over 100 MB for a few seconds. A separate process gives all of it back.
fn import_elsewhere(database: PathBuf) -> impl Fn(Kind, &dyn guardian_registry::Ecosystem, &Path) -> Result<(), Error> {
    move |kind, eco, archive| {
        let (command, list) = match kind {
            Kind::Advisories => ("import", None),
            Kind::Checksums => ("import-checksums", None),
            Kind::Warnings(list) => ("import-list", Some(list)),
        };
        let mut import = std::process::Command::new(std::env::current_exe()?);
        let status = import.arg(command).arg(&database).arg(eco.id()).arg(archive).args(list).status()?;
        if status.success() { Ok(()) } else { Err("the import failed".into()) }
    }
}

/// A socket that only this user and root can open. As a service this user is root, so `people` opens it to the
/// administrators of this Mac as well.
fn bind(path: &Path, people: bool) -> std::io::Result<UnixListener> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    // SAFETY: this call has no conditions.
    if people && unsafe { libc::geteuid() } == 0 {
        std::os::unix::fs::chown(path, None, Some(ADMIN))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o660))?;
    }
    Ok(listener)
}

/// The first line on a connection from the extension.
#[derive(Deserialize)]
#[serde(default)]
struct Preface {
    address: String,
    /// Absent from an extension that knows only one.
    port: u16,
    pid: i32,
    /// Names the program for good, for exceptions.
    token: String,
    /// Not a connection of a tool: the extension wants to know what to hand over, now and whenever it changes.
    watch: bool,
}
impl Default for Preface {
    fn default() -> Self {
        Self { address: String::new(), port: 443, pid: -1, token: String::new(), watch: false }
    }
}

/// The next connection. An error, such as too many open files, passes. Trying again at once would only burn CPU.
async fn accept(listener: &UnixListener) -> UnixStream {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => return stream,
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn accept_extension(
    listener: UnixListener,
    server: server::Server,
    repositories: Arc<Repositories>,
    health: Arc<health::Health>,
    served: bool,
) {
    let projects = Arc::default();
    loop {
        let stream = accept(&listener).await;
        let (server, projects, repositories, health) = (server.clone(), Arc::clone(&projects), repositories.clone(), health.clone());
        tokio::spawn(async move {
            if let Err(e) = from_extension(stream, server, projects, &repositories, &health, served).await {
                guardian_log::warn!("a connection failed: {e}");
            }
        });
    }
}

async fn from_extension(
    stream: UnixStream,
    server: server::Server,
    projects: Projects,
    repositories: &Repositories,
    health: &health::Health,
    served: bool,
) -> Result<(), Error> {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), (&mut stream).take(4096).read_line(&mut line)).await??;
    let preface: Preface = serde_json::from_str(&line)?;
    if preface.watch {
        let _present = health.present();
        let mut places = repositories.places();
        loop {
            let line = format!("{}\n", *places.borrow_and_update());
            stream.write_all(line.as_bytes()).await?;
            tokio::select! {
                changed = places.changed() => changed?,
                // It never says anything more, so this is its end.
                _ = stream.read_u8() => return Ok(()),
            }
        }
    }
    let origin = Process::new(preface.pid, projects, server.clone());
    let exception = tokio::task::block_in_place(|| exceptions::of(preface.pid, &peer::Who::read(&preface.token)?));
    if preface.port != 443 && !server.checks(&guardian_registry::authority(&preface.address, preface.port, 443)) {
        let policy = server.store().policy();
        if served
            && !policy.off
            && exception.and_then(|e| e.host(preface.address.trim_end_matches('.'))).is_none()
            && let local::Way::Close(eco) = local::own_connection(preface.address.trim_end_matches('.'), preface.pid, &policy)
        {
            went_around(eco, &preface.address, &server, &origin);
            return Ok(());
        }
        return plain::route(stream, plain::Target::Address(preface.address, preface.port), server.store(), repositories, Arc::new(origin))
            .await;
    }
    let target = Target::Address(preface.address, preface.port, exception, preface.pid);
    route(stream, target, server, Arc::new(origin), served).await
}

/// A tool asked a registry itself while it is meant to ask the server on this Mac, and was not let through.
fn went_around(eco: &'static dyn guardian_registry::Ecosystem, host: &str, server: &server::Server, origin: &dyn Origin) {
    let (project, tool) = origin.resolve();
    guardian_log::info!(host, tool, project, "closed a connection of a tool that does not ask our server");
    // Shown like a tool that hangs up on our certificate: it has to be set up.
    let eco = eco.id();
    let event = Event { at: guardian_proxy::now(), eco, result: "untrusted", detail: host.into(), project, tool, ..Default::default() };
    server.store().record(event);
}

async fn accept_containers(
    listener: TcpListener,
    network: containers::Network,
    server: server::Server,
    projects: Arc<containers::Projects>,
    plain: Option<Arc<Repositories>>,
) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        // Only containers on this network, never other machines.
        if !network.contains(peer.ip()) {
            continue;
        }
        let _ = stream.set_nodelay(true);
        let (server, projects, plain) = (server.clone(), projects.clone(), plain.clone());
        tokio::spawn(async move {
            let project = projects.of(peer.ip()).await;
            tokio::task::block_in_place(|| link(server.store(), None, Path::new(&project), Path::new(&project)));
            let origin = Arc::new(containers::Container(project));
            let done = match plain {
                Some(known) => plain::route(stream, plain::Target::Container(peer), server.store(), &known, origin).await,
                // Containers trust our certificate inside, and cannot reach a server on this Mac.
                None => route(stream, Target::Redirected(peer), server, origin, false).await,
            };
            if let Err(e) = done {
                guardian_log::warn!("a connection of a container failed: {e}");
            }
        });
    }
}

/// Where a connection was going.
enum Target {
    /// And whether the program that asks is an exception, and its process.
    Address(String, u16, Option<&'static exceptions::Exception>, i32),
    Redirected(std::net::SocketAddr),
}

/// How long a connection may take to say where it goes.
const PATIENCE: Duration = Duration::from_secs(30);

/// Reads the TLS server name. Registries are checked, everything else is passed on unread and without a trace.
async fn route<S>(mut stream: S, target: Target, server: server::Server, origin: Arc<dyn Origin>, served: bool) -> Result<(), Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut first = Vec::with_capacity(2048);
    // Whoever takes too long, or says too much, is not passed on. It could name a registry in the end.
    let name = tokio::time::timeout(PATIENCE, async {
        loop {
            if stream.read_buf(&mut first).await? == 0 {
                return Ok::<_, Error>(Err(()));
            }
            match sni::parse(&first) {
                sni::Hello::Name(name) => return Ok(Ok(Some(name.trim_end_matches('.').to_ascii_lowercase()))),
                sni::Hello::Incomplete if first.len() < 65_536 => {}
                sni::Hello::Incomplete => return Err("its greeting is too long".into()),
                sni::Hello::None => return Ok(Ok(None)),
            }
        }
    });
    let Ok(name) = name.await.map_err(|_| "its greeting took too long")?? else { return Ok(()) };
    let mut stream = Rewind { first: first.into(), inner: stream };
    let excepted = match (&target, name.as_deref()) {
        (Target::Address(_, _, Some(e), _), Some(name)) => {
            e.host(name).inspect(|host| guardian_log::debug!(host, "passed on unchecked for the {}", e.name()))
        }
        _ => None,
    };
    // Whoever uses a server without a name says no name either. Then it counts where the connection was going.
    let destination = match (&target, &name) {
        (Target::Redirected(peer), None) => {
            let peer = *peer;
            tokio::task::spawn_blocking(move || containers::destination(peer)).await?
        }
        _ => None,
    };
    let (address, port) = match &target {
        Target::Address(address, port, ..) => (Some(address.clone()), *port),
        Target::Redirected(_) => (destination.map(|d| d.ip().to_canonical().to_string()), 443),
    };
    let full = name.clone().or(address).map(|host| guardian_registry::authority(&host, port, 443));
    // Some hosts serve much else, such as container images. Only the package manager itself matters there.
    let concerns = |host: &str| match server::registry(host).and_then(|(e, h)| e.only_for(h)) {
        Some(part) => matches!(target, Target::Address(_, _, _, pid) if tokio::task::block_in_place(|| process::is_from(pid, part))),
        None => true,
    };
    let mut checked = full.as_deref().filter(|n| excepted.is_none() && !server.store().policy().off && server.checks(n) && concerns(n));
    if served
        && let Some(name) = checked
        && let Target::Address(.., pid) = &target
    {
        match local::own_connection(name, *pid, &server.store().policy()) {
            local::Way::Serve => {}
            local::Way::PassOn => checked = None,
            local::Way::Close(eco) => {
                went_around(eco, name, &server, &*origin);
                return Ok(());
            }
        }
    }
    if let Some(name) = checked {
        let result = server.registry(stream, name, origin.clone()).await;
        if let Err(e) = &result
            && server::rejected(&**e)
            && let Some(eco) = server.ecosystem(name)
        {
            // Without this, people see only a certificate error in their tool, and nobody knows which tool it was.
            let (project, tool) = origin.resolve();
            guardian_log::warn!(host = name, tool, project, "a tool hung up on our certificate");
            let event =
                Event { at: guardian_proxy::now(), eco, result: "untrusted", detail: name.into(), project, tool, ..Default::default() };
            server.store().record(event);
            return Ok(());
        }
        return result;
    }
    // macOS hands over connections to a registry only. One that names another server, or none, would go there unchecked.
    // Other servers can share an address with a registry, so a mere address says nothing.
    if let Target::Address(address, port, ..) = &target
        && excepted.is_none()
        && !server.store().policy().off
        && match &name {
            Some(name) => {
                !server.checks(&guardian_registry::authority(name, *port, 443))
                    && server.checks(&guardian_registry::authority(address.trim_end_matches('.'), *port, 443))
            }
            None => true,
        }
    {
        return Err(format!("a connection to {address} did not say who it is for").into());
    }
    let mut upstream = match (target, name) {
        (Target::Address(..), _) if let Some(host) = excepted => TcpStream::connect((host, 443)).await?,
        (Target::Address(a, port, ..), _) => TcpStream::connect((a.as_str(), port)).await?,
        // The container chose the name. It must not lead to what only this Mac can reach, such as its own services.
        (Target::Redirected(_), Some(name)) if let Some(public) = containers::public(&name, 443).await => {
            TcpStream::connect(&public[..]).await?
        }
        (Target::Redirected(peer), _) => {
            let to = match destination {
                Some(to) => Some(to),
                None => tokio::task::spawn_blocking(move || containers::destination(peer)).await?,
            };
            TcpStream::connect(to.ok_or("the original address is not known")?).await?
        }
    };
    tokio::io::copy_bidirectional(&mut stream, &mut upstream).await?;
    Ok(())
}

/// Folder to project. Finding the project reads several folders, and an install asks thousands of times.
type Projects = Arc<Mutex<HashMap<PathBuf, String>>>;

struct Process {
    pid: i32,
    /// The process and its parents, which shows whether a terminal, an IDE or an agent started it.
    tool: String,
    /// Where it was when it connected. Short-lived tools can be gone when the answer arrives.
    start: Option<PathBuf>,
    projects: Projects,
    server: server::Server,
    /// The temporary folder that was looked at last. A connection can serve several projects one after the other.
    linked: Mutex<PathBuf>,
}

/// Remembers which project a temporary folder is used for. That can only be seen while its programs run.
fn link(store: &Store, pid: Option<i32>, cwd: &Path, project: &Path) {
    let path = project.to_string_lossy();
    if !process::is_temporary(project) || store.is_linked(&path).unwrap_or(true) {
        return;
    }
    if let Some(owner) = process::owner(pid, cwd).filter(|o| o != project)
        && let Err(e) = store.link_folder(&path, &owner.to_string_lossy(), "scratch")
    {
        guardian_log::warn!("could not remember a folder: {e}");
    }
}

impl Process {
    fn new(pid: i32, projects: Projects, server: server::Server) -> Self {
        Self { pid, tool: process::chain(pid).join(" > "), start: process::cwd(pid), projects, server, linked: Mutex::default() }
    }
}

impl Origin for Process {
    fn resolve(&self) -> (String, String) {
        let Some(cwd) = process::cwd(self.pid).or_else(|| self.start.clone()) else { return (String::new(), self.tool.clone()) };
        let mut projects = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        if projects.len() > 4096 {
            projects.clear();
        }
        let project = projects
            .entry(cwd.clone())
            .or_insert_with_key(|cwd| process::project(cwd).map(|p| p.display().to_string()).unwrap_or_default())
            .clone();
        drop(projects);
        if process::is_temporary(Path::new(&project)) {
            let mut linked = self.linked.lock().unwrap_or_else(|e| e.into_inner());
            if *linked != cwd {
                link(self.server.store(), Some(self.pid), &cwd, Path::new(&project));
                *linked = cwd;
            }
        }
        (project, self.tool.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn java_on_this_mac_trusts_the_server_for_tools_and_containers_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let ours = guardian_proxy::Authority::open_for_tools(&dir.path().join("a"), "A", &["a.test"]).unwrap().root_pem;
        let local = guardian_proxy::local::certificate(&dir.path().join("b")).unwrap().root_pem;
        // The number of certificates in a list that Java reads.
        let entries = |file: std::path::PathBuf| u32::from_be_bytes(std::fs::read(file).unwrap()[8..12].try_into().unwrap());
        let (here, inside) = (dir.path().join(guardian_setup::JAVA), dir.path().join(guardian_setup::TRUST).join(guardian_setup::JAVA));
        super::write_trust(dir.path(), &[&ours], None).unwrap();
        let without = entries(here.clone());
        assert_eq!((entries(inside.clone()), without > 100), (without, true), "the public ones and ours");
        super::write_trust(dir.path(), &[&ours], Some(&local)).unwrap();
        assert_eq!((entries(here.clone()), entries(inside.clone())), (without + 1, without), "not in containers");
        // Back without it, as after a change of the mode.
        super::write_trust(dir.path(), &[&ours], None).unwrap();
        assert_eq!(entries(here), without);
    }

    #[test]
    fn the_extension_claims_exactly_the_registries_we_know() {
        let swift = include_str!("../../../macos/Shared/Registries.swift");
        let list = swift.split_once("hosts = [").unwrap().1.split_once(']').unwrap().0;
        let mut claimed: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
        let mut known = guardian_proxy::server::hosts();
        claimed.sort_unstable();
        known.sort_unstable();
        assert_eq!(claimed, known);
    }
}

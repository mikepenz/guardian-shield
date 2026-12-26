//! The mode without a certificate that macOS trusts, see `docs/mirror-mode.md`: tools ask a server on this Mac, and
//! their own connections to registries are closed.

use crate::{Process, Projects, process};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use guardian_core::{Policy, Store};
use guardian_proxy::{Engine, Error, Origin, local, server};
use guardian_registry::Ecosystem;
use security_framework::trust_settings::{Domain, TrustSettings, TrustSettingsForCertificate};
use std::{
    ffi::{c_char, c_int},
    fs, io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    os::{fd::FromRawFd, unix::fs::PermissionsExt},
    path::Path,
    sync::{Arc, OnceLock},
};

/// In the data folder: the certificate of the server, for tools.
pub const FOLDER: &str = "local";
/// The name of the sockets in the description of the service.
const SOCKETS: &std::ffi::CStr = c"Local";
/// In the state of the store: the address that tools ask, empty while there is no such server.
pub const ADDRESS: &str = "local_server";
/// In the state of the store: set while another program holds the port on one of the addresses.
pub const TAKEN: &str = "local_server_taken";

unsafe extern "C" {
    fn launch_activate_socket(name: *const c_char, fds: *mut *mut c_int, count: *mut usize) -> c_int;
}

/// The sockets that macOS holds for us, also while we are not running. None if it did not start us with any.
pub fn held() -> Vec<TcpListener> {
    let (mut fds, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: the name is a string, and both results are written by the call.
    if unsafe { launch_activate_socket(SOCKETS.as_ptr(), &mut fds, &mut count) } != 0 || fds.is_null() {
        return Vec::new();
    }
    // SAFETY: the call gave this many descriptors, which now belong to us, in an array that we have to free.
    unsafe {
        let all = std::slice::from_raw_parts(fds, count).iter().map(|fd| TcpListener::from_raw_fd(*fd)).collect();
        libc::free(fds.cast());
        all
    }
}

/// For development, without macOS holding them: binds both addresses itself.
pub fn bound(port: u16) -> io::Result<Vec<TcpListener>> {
    [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))]
        .into_iter()
        .map(TcpListener::bind)
        .collect()
}

/// The sockets that can be used. macOS also hands over one that it could not bind, as another program had the port. That
/// one has no port and never listens.
fn usable(sockets: Vec<TcpListener>) -> Vec<(TcpListener, SocketAddr)> {
    sockets.into_iter().filter_map(|s| s.local_addr().ok().filter(|a| a.port() != 0).map(|a| (s, a))).collect()
}

/// Forgets what an earlier run said about its server.
pub fn stopped(data: &Path, store: &Store) -> Result<(), Error> {
    let _ = fs::remove_file(data.join(guardian_setup::HELD));
    store.set_state(ADDRESS, "")?;
    Ok(store.set_state(TAKEN, "")?)
}

/// Serves tools on this Mac, over HTTPS with a certificate that only they are told about, or without encryption.
/// `port` is the one that the tools were told, if known.
pub fn start(
    tls: bool,
    sockets: Vec<TcpListener>,
    port: Option<u16>,
    engine: Arc<Engine>,
    data: &Path,
    server: server::Server,
    store: &Store,
) -> Result<(), Error> {
    stopped(data, store)?;
    let sockets = usable(sockets);
    // Tools are told the first address.
    let port = port.or_else(|| sockets.first().map(|(_, a)| a.port()));
    if sockets.len() < local::ADDRESSES.len() {
        // Whoever holds the other one could answer tools that ask there.
        guardian_log::error!("another program holds the port of the local server, so tools can reach that one");
        store.set_state(TAKEN, "yes")?;
        store.audit("local-server", "another program holds its port")?;
    } else if let Some(port) = port {
        // The installer keeps the sockets over an update only if both are ours.
        fs::write(data.join(guardian_setup::HELD), port.to_string())?;
    }
    let authority = tls.then(|| certificate(data)).transpose()?;
    let scheme = if tls { "https" } else { "http" };
    store.set_state(ADDRESS, &port.map_or_else(String::new, |p| format!("{scheme}://127.0.0.1:{p}")))?;
    let front = local::Local::new(engine, authority.as_ref());
    let projects: Projects = Arc::default();
    for (socket, _) in sockets {
        socket.set_nonblocking(true)?;
        let socket = tokio::net::TcpListener::from_std(socket)?;
        let (projects, server) = (projects.clone(), server.clone());
        let serving = front.clone().serve(socket, move |peer, here| {
            Arc::new(Caller { peer, here, projects: projects.clone(), server: server.clone(), process: OnceLock::new() })
        });
        tokio::spawn(async move {
            if let Err(e) = serving.await {
                guardian_log::error!("the local server ended: {e}");
            }
        });
    }
    Ok(())
}

/// The root of the server for tools while it uses HTTPS. Java reads one list of certificates and needs it in there.
pub fn root(data: &Path, store: &Store) -> Option<String> {
    store.state(ADDRESS).ok().flatten().filter(|a| a.starts_with("https:"))?;
    fs::read_to_string(data.join(FOLDER).join(guardian_setup::ROOT)).ok()
}

/// The certificate of the server and, for tools that read only one list, the public certificates with it.
fn certificate(data: &Path) -> Result<guardian_proxy::Authority, Error> {
    let folder = data.join(FOLDER);
    fs::create_dir_all(&folder)?;
    // Tools read in here. The keys have their own permissions.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
    let authority = local::certificate(&folder)?;
    let mut bundle = fs::read("/etc/ssl/cert.pem")?;
    // Tools that take this list trust nothing else, also not the root of a company that was added to this Mac.
    bundle.extend(added_roots().bytes());
    bundle.extend(format!("\n{}", authority.root_pem).bytes());
    let file = folder.join(guardian_setup::BUNDLE);
    if fs::read(&file).is_ok_and(|old| old == bundle) {
        return Ok(authority);
    }
    // In one step, since a build can be reading it.
    let temp = file.with_extension("new");
    fs::write(&temp, bundle)?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))?;
    fs::rename(temp, file)?;
    Ok(authority)
}

/// The certificates that an administrator or a company made this Mac trust, without ours.
fn added_roots() -> String {
    let admin = TrustSettings::new(Domain::Admin);
    let Ok(all) = admin.iter() else { return String::new() };
    all.filter(|certificate| {
        let trusted = matches!(
            admin.tls_trust_settings_for_certificate(certificate),
            Ok(None | Some(TrustSettingsForCertificate::TrustRoot | TrustSettingsForCertificate::TrustAsRoot))
        );
        trusted && !certificate.subject_summary().starts_with("Guardian Shield")
    })
    .map(|certificate| {
        let der = BASE64_STANDARD.encode(certificate.to_der());
        let lines: Vec<_> = der.as_bytes().chunks(64).map(String::from_utf8_lossy).collect();
        format!("\n-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", lines.join("\n"))
    })
    .collect()
}

/// A program at the other end of a connection to the server. Who it is gets looked up once, when first asked.
struct Caller {
    peer: SocketAddr,
    here: SocketAddr,
    projects: Projects,
    server: server::Server,
    process: OnceLock<Option<Process>>,
}

impl Caller {
    fn process(&self) -> Option<&Process> {
        let found = self.process.get_or_init(|| {
            let pid = process::of_connection(self.peer.port(), self.here.port())?;
            Some(Process::new(pid, self.projects.clone(), self.server.clone()))
        });
        found.as_ref()
    }
}

impl Origin for Caller {
    fn resolve(&self) -> (String, String) {
        self.process().map(Origin::resolve).unwrap_or_default()
    }
    fn user(&self) -> Option<u32> {
        process::user(self.process()?.pid)
    }
}

/// What to do with a program's own connection to a registry while tools are told to ask the server on this Mac.
pub enum Way {
    /// Check it as without the server.
    Serve,
    /// Unchecked, as the person wanted.
    PassOn,
    Close(&'static dyn Ecosystem),
}

pub fn own_connection(host: &str, pid: i32, policy: &Policy) -> Way {
    way(host, pid, policy, |part| process::is_from(pid, part))
}

/// `from` tells whether the program, or one that started it, has this part in its path.
fn way(host: &str, pid: i32, policy: &Policy, from: impl Fn(&str) -> bool) -> Way {
    // The check whether our protection is on asks a registry from outside. It is told to trust our certificate.
    if process::parent(pid) == Some(std::process::id() as i32) && process::path(pid).as_deref() == Some("/usr/bin/curl") {
        return Way::Serve;
    }
    match server::registry(host) {
        Some((eco, host)) if !policy.direct.iter().any(|d| d == eco.id()) => match eco.closes_only(host) {
            // The same host serves much else, and the connection says no more than the name of the host.
            Some(part) if !from(part) => Way::PassOn,
            _ => Way::Close(eco),
        },
        // Also a repository that a person added, which the server does not have.
        _ => Way::PassOn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_without_a_port_is_not_used() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let both = bound(port).unwrap();
        assert!(bound(port).is_err(), "held");
        // As macOS hands over a socket that it could not bind.
        // SAFETY: these calls have no conditions, and the new descriptor belongs to nobody else.
        let unbound = unsafe { TcpListener::from_raw_fd(libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0)) };
        let all = both.into_iter().chain([unbound]).collect();
        let used: Vec<_> = usable(all).into_iter().map(|(_, a)| a.port()).collect();
        assert_eq!(used, [port, port]);
    }

    #[test]
    fn the_root_of_the_server_is_for_java_while_it_uses_https() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        assert_eq!(root(dir.path(), &store), None, "no server");
        let ours = certificate(dir.path()).unwrap().root_pem;
        for (address, root_is_there) in [("", false), ("http://127.0.0.1:31999", false), ("https://127.0.0.1:31999", true)] {
            store.set_state(ADDRESS, address).unwrap();
            assert_eq!(root(dir.path(), &store), root_is_there.then(|| ours.clone()), "{address}");
        }
    }

    #[test]
    fn roots_that_were_added_to_this_mac_can_be_read() {
        let roots = added_roots();
        assert_eq!(roots.matches("BEGIN CERTIFICATE").count(), roots.matches("END CERTIFICATE").count());
        assert!(!roots.contains("Guardian Shield"));
    }

    #[test]
    fn a_host_with_much_else_is_closed_for_java_only() {
        let me = std::process::id() as i32;
        let policy = Policy::default();
        let way = |host: &str, java: bool| match way(host, me, &policy, |part| java && part == "/bin/java") {
            Way::Serve => "serve".to_owned(),
            Way::PassOn => "pass on".to_owned(),
            Way::Close(eco) => format!("close {}", eco.id()),
        };
        assert_eq!(way("dl.google.com", true), "close maven");
        assert_eq!(way("dl.google.com", false), "pass on", "Chrome and Android Studio come from here");
        assert_eq!(way("repo.maven.apache.org", false), "close maven", "nothing else comes from here");
        assert_eq!(way("plugins.gradle.org", false), "pass on", "a website as well");
        assert_eq!(way("repo1.maven.org", false), "close maven");
    }

    #[test]
    fn a_program_of_its_own_does_not_reach_a_registry() {
        let me = std::process::id() as i32;
        let mut policy = Policy::default();
        let way = |host: &str, policy: &Policy| match own_connection(host, me, policy) {
            Way::Serve => "serve".to_owned(),
            Way::PassOn => "pass on".to_owned(),
            Way::Close(eco) => format!("close {}", eco.id()),
        };
        assert_eq!(way("registry.npmjs.org", &policy), "close npm");
        assert_eq!(way("registry.yarnpkg.com", &policy), "close npm");
        assert_eq!(way("repo.maven.apache.org", &policy), "close maven");
        assert_eq!(way("repo.example.com", &policy), "pass on", "added by a person, or nothing of ours");
        policy.direct = vec!["maven".into()];
        assert_eq!(
            (way("repo.maven.apache.org", &policy), way("files.pythonhosted.org", &policy)),
            ("pass on".into(), "close pypi".into())
        );
    }
}

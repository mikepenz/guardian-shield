//! The mode without a certificate that macOS trusts, see `docs/mirror-mode.md`: tools ask a server on this Mac, and
//! their own connections to registries are closed.

use crate::{Process, Projects, process};
use guardian_core::{Policy, Store};
use guardian_proxy::{Engine, Error, Origin, local, server};
use guardian_registry::Ecosystem;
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

/// Serves tools on this Mac, over HTTPS with a certificate that only they are told about, or without encryption.
pub fn start(
    tls: bool,
    sockets: Vec<TcpListener>,
    engine: Arc<Engine>,
    data: &Path,
    server: server::Server,
    store: &Store,
) -> Result<(), Error> {
    let sockets = usable(sockets);
    if sockets.len() < local::ADDRESSES.len() {
        // Whoever holds the other one could answer tools that ask there.
        guardian_log::error!("another program holds the port of the local server, so tools can reach that one");
        store.audit("local-server", "another program holds its port")?;
    }
    let authority = tls.then(|| certificate(data)).transpose()?;
    // Tools are told the first address.
    let port = sockets.iter().find(|(_, a)| a.is_ipv4()).map(|(_, a)| a.port());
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

/// The certificate of the server and, for tools that read only one list, the public certificates with it.
fn certificate(data: &Path) -> Result<guardian_proxy::Authority, Error> {
    let folder = data.join(FOLDER);
    fs::create_dir_all(&folder)?;
    // Tools read in here. The keys have their own permissions.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
    let authority = local::certificate(&folder)?;
    let mut bundle = fs::read("/etc/ssl/cert.pem")?;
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
    // The check whether our protection is on asks a registry from outside. It is told to trust our certificate.
    if process::parent(pid) == Some(std::process::id() as i32) && process::path(pid).as_deref() == Some("/usr/bin/curl") {
        return Way::Serve;
    }
    match server::registry(host) {
        Some((eco, _)) if !policy.direct.iter().any(|d| d == eco.id()) => Way::Close(eco),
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

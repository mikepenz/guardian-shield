//! Finds which project a process works for: process, working directory, parents, project root.
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};

const PROC_PIDTBSDINFO: c_int = 3;
const PROC_PIDVNODEPATHINFO: c_int = 9;
const PROC_PIDLISTFDS: c_int = 1;
const PROC_PIDFDSOCKETINFO: c_int = 3;
const PROX_FDTYPE_SOCKET: u32 = 2;
const SOCKINFO_TCP: i32 = 2;
const FD_INFO_SIZE: usize = 8; // sizeof(struct proc_fdinfo)
const SOCKET_INFO_SIZE: usize = 792; // sizeof(struct socket_fdinfo)
const SOCKET_KIND: usize = 256; // offsetof(psi.soi_kind)
const SOCKET_FOREIGN_PORT: usize = 264; // offsetof(psi.soi_proto.pri_tcp.tcpsi_ini.insi_fport)
const SOCKET_LOCAL_PORT: usize = 268; // offsetof(psi.soi_proto.pri_tcp.tcpsi_ini.insi_lport)
const VNODE_INFO_SIZE: usize = 152; // sizeof(struct vnode_info), before vip_path
const PATH_LEN: usize = 1024; // MAXPATHLEN
const BSD_INFO_SIZE: usize = 136; // sizeof(struct proc_bsdinfo)
const BSD_INFO_PPID: usize = 16; // offsetof(pbi_ppid)
const BSD_INFO_UID: usize = 20; // offsetof(pbi_uid)

unsafe extern "C" {
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    fn proc_pidfdinfo(pid: c_int, fd: c_int, flavor: c_int, buffer: *mut c_void, size: c_int) -> c_int;
}

fn info<const N: usize>(pid: i32, flavor: c_int) -> Option<[u8; N]> {
    let mut buffer = [0u8; N];
    // SAFETY: the buffer is N bytes long and the kernel writes at most that many.
    let n = unsafe { proc_pidinfo(pid, flavor, 0, buffer.as_mut_ptr().cast(), N as c_int) };
    (n as usize == N).then_some(buffer)
}

pub fn cwd(pid: i32) -> Option<PathBuf> {
    // struct proc_vnodepathinfo { vnode_info_path cdir, rdir }
    let b = info::<{ 2 * (VNODE_INFO_SIZE + PATH_LEN) }>(pid, PROC_PIDVNODEPATHINFO)?;
    let path = CStr::from_bytes_until_nul(&b[VNODE_INFO_SIZE..VNODE_INFO_SIZE + PATH_LEN]).ok()?;
    (!path.is_empty()).then(|| PathBuf::from(path.to_string_lossy().into_owned()))
}

pub fn path(pid: i32) -> Option<String> {
    let mut b = [0u8; 4096];
    // SAFETY: the buffer length is passed along.
    let n = unsafe { proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) };
    if n <= 0 {
        return None;
    }
    // SAFETY: proc_pidpath terminates the string.
    Some(unsafe { CStr::from_ptr(b.as_ptr().cast::<c_char>()) }.to_string_lossy().into_owned())
}

fn number(pid: i32, at: usize) -> Option<u32> {
    let b = info::<BSD_INFO_SIZE>(pid, PROC_PIDTBSDINFO)?;
    Some(u32::from_ne_bytes(b[at..at + 4].try_into().ok()?))
}

pub fn parent(pid: i32) -> Option<i32> {
    number(pid, BSD_INFO_PPID).map(|p| p as i32)
}

/// Who runs it.
pub fn user(pid: i32) -> Option<u32> {
    number(pid, BSD_INFO_UID)
}

pub fn all() -> Vec<i32> {
    // More room than macOS allows processes for one person.
    let mut pids = vec![0i32; 16_384];
    // SAFETY: the size is given in bytes and the kernel writes at most that many.
    let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * size_of::<i32>()) as c_int) };
    pids.truncate(n.max(0) as usize);
    pids
}

/// Whether the process has the TCP connection that goes from its port `from` to the port `to`.
fn has_connection(pid: i32, from: u16, to: u16) -> bool {
    // SAFETY: without a buffer, the kernel only says how much room is needed.
    let needed = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return false;
    }
    // Some more, for what was opened just now.
    let mut fds = vec![0u8; needed as usize + 32 * FD_INFO_SIZE];
    // SAFETY: the size of the buffer is passed along.
    let n = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), fds.len() as c_int) };
    let number = |b: &[u8], at: usize| u32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    // Ports are in the order of the network, in the first half of an `int`.
    let port = |b: &[u8], at: usize| u16::from_be_bytes([b[at], b[at + 1]]);
    let listed = fds[..(n.max(0) as usize).min(fds.len())].as_chunks::<FD_INFO_SIZE>().0;
    listed.iter().filter(|f| number(&f[..], 4) == PROX_FDTYPE_SOCKET).any(|f| {
        let mut b = [0u8; SOCKET_INFO_SIZE];
        // SAFETY: the buffer has the size that is passed along.
        let n = unsafe {
            proc_pidfdinfo(pid, number(&f[..], 0) as c_int, PROC_PIDFDSOCKETINFO, b.as_mut_ptr().cast(), SOCKET_INFO_SIZE as c_int)
        };
        n as usize == SOCKET_INFO_SIZE
            && number(&b, SOCKET_KIND) as i32 == SOCKINFO_TCP
            && port(&b, SOCKET_LOCAL_PORT) == from
            && port(&b, SOCKET_FOREIGN_PORT) == to
    })
}

/// The process at the other end of a connection on this Mac, from its port `from` to the port `to`. Looks at every
/// process, so the last one that was found is asked first: tools open many connections at once.
pub fn of_connection(from: u16, to: u16) -> Option<i32> {
    static LAST: AtomicI32 = AtomicI32::new(0);
    let last = LAST.load(Ordering::Relaxed);
    // Also the server side of the connection names these two ports, the other way round, so it cannot be taken for it.
    if last > 0 && has_connection(last, from, to) {
        return Some(last);
    }
    // The newest first: whoever just connected was likely just started.
    let mut pids = all();
    pids.sort_unstable_by(|a, b| b.cmp(a));
    let found = pids.into_iter().find(|p| *p > 0 && has_connection(*p, from, to))?;
    LAST.store(found, Ordering::Relaxed);
    Some(found)
}

/// Folders for things that do not last.
pub fn is_temporary(path: &Path) -> bool {
    ["/private/tmp", "/tmp", "/private/var/tmp", "/private/var/folders", "/var/folders"].iter().any(|t| path.starts_with(t))
}

/// The part of a temporary path that one program made for itself, such as the scratch folder of one agent session.
/// Whatever else is below it belongs together.
pub fn scratch_root(path: &Path) -> Option<PathBuf> {
    // Below `folders`, macOS has three levels of its own. Agents sort by person and then by session.
    let (base, own) = [("/private/tmp", 3), ("/tmp", 3), ("/private/var/folders", 4), ("/var/folders", 4)]
        .into_iter()
        .find(|(b, _)| path.starts_with(b))?;
    let root: PathBuf = path.components().take(Path::new(base).components().count() + own).collect();
    (root != path && root.starts_with(base)).then_some(root)
}

/// How some agents write the path of a project into the name of its scratch folder.
pub fn folder_name(project: &str) -> String {
    project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// The project someone works on while they use a temporary folder: that of the first parent that is somewhere else.
/// Build services such as Gradle's have no such parent, so whoever else works in the folder is asked as well.
pub fn owner(pid: Option<i32>, folder: &Path) -> Option<PathBuf> {
    let above = |pid: i32| {
        let parents = std::iter::successors(parent(pid), |p| parent(*p)).take_while(|p| *p > 1).take(24);
        parents.filter_map(cwd).filter(|c| !is_temporary(c)).find_map(|c| project(&c)).map(|p| worktree(&p).unwrap_or(p))
    };
    pid.and_then(above).or_else(|| all().into_iter().filter(|p| cwd(*p).is_some_and(|c| c == folder)).find_map(above))
}

/// The repository a Git worktree was made from. Git writes it down on both sides, and both have to agree.
pub fn worktree(dir: &Path) -> Option<PathBuf> {
    let read = |p: &Path| std::fs::metadata(p).ok().filter(|m| m.is_file() && m.len() < 8192).and_then(|_| std::fs::read_to_string(p).ok());
    let entry = dir.join(read(&dir.join(".git"))?.strip_prefix("gitdir:")?.trim());
    let back = entry.join(read(&entry.join("gitdir"))?.trim());
    if back.canonicalize().ok()? != dir.join(".git").canonicalize().ok()? {
        return None;
    }
    let git = entry.parent().filter(|p| p.ends_with("worktrees"))?.parent()?.canonicalize().ok()?;
    // Without a folder of its own it is a bare repository.
    Some(if git.ends_with(".git") { git.parent()?.to_path_buf() } else { git })
}

/// Whether the process or one that started it is a program with `part` in its path.
pub fn is_from(pid: i32, part: &str) -> bool {
    std::iter::successors(Some(pid), |p| parent(*p)).take_while(|p| *p > 1).take(24).any(|p| path(p).is_some_and(|p| p.contains(part)))
}

/// Names from the oldest useful parent down to the process itself.
pub fn chain(pid: i32) -> Vec<String> {
    let (mut names, mut current) = (Vec::new(), pid);
    while current > 1 && names.len() < 12 {
        let Some(p) = path(current) else { break };
        names.push(p.rsplit('/').next().unwrap_or(&p).to_owned());
        current = parent(current).unwrap_or(0);
    }
    names.reverse();
    names
}

/// The nearest folder upwards that looks like a project; a Git root wins over nested manifests.
pub fn project(start: &Path) -> Option<PathBuf> {
    // macOS keeps even the service out of some folders, such as Documents. Then the folder itself is the best answer.
    if std::fs::read_dir(start).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
        return Some(start.to_path_buf());
    }
    let mut manifest = None;
    // A home folder can be a Git repository with settings, but it is not a project.
    for dir in start.ancestors().take_while(|d| d.parent().is_some_and(|p| p != Path::new("/Users"))) {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        if has_manifest(dir) {
            manifest = Some(dir.to_path_buf());
        }
    }
    manifest
}

fn has_manifest(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .is_ok_and(|mut files| files.any(|f| f.is_ok_and(|f| f.file_name().to_str().is_some_and(guardian_registry::is_manifest))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_own_process() {
        let pid = std::process::id() as i32;
        assert_eq!(cwd(pid).unwrap(), std::env::current_dir().unwrap());
        assert_eq!(path(pid).unwrap(), std::env::current_exe().unwrap().to_string_lossy());
        assert_eq!(parent(pid).unwrap(), std::os::unix::process::parent_id() as i32);
        // SAFETY: this call has no conditions.
        assert_eq!(user(pid).unwrap(), unsafe { libc::geteuid() });
    }

    #[test]
    fn finds_who_is_at_the_other_end_of_a_connection() {
        for address in ["127.0.0.1:0", "[::1]:0"] {
            let server = std::net::TcpListener::bind(address).unwrap();
            let port = server.local_addr().unwrap().port();
            let script = format!(
                "import socket,sys; s=socket.create_connection(({:?},{port})); print(s.getsockname()[1],flush=True); sys.stdin.read()",
                server.local_addr().unwrap().ip().to_string()
            );
            let mut client = std::process::Command::new("/usr/bin/python3")
                .args(["-I", "-c", &script])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let _accepted = server.accept().unwrap();
            let mut from = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(client.stdout.take().unwrap()), &mut from).unwrap();
            let from: u16 = from.trim().parse().unwrap();
            let found = [of_connection(from, port), of_connection(from, port)];
            let found = found.map(|f| f.and_then(path));
            client.kill().unwrap();
            client.wait().unwrap();
            assert!(found.iter().all(|p| p.as_deref().is_some_and(|p| p.to_lowercase().contains("python"))), "{address}: {found:?}");
            assert_eq!(of_connection(from, port), None, "{address}: it has ended");
        }
    }

    #[test]
    fn follows_a_worktree_back_only_if_both_sides_agree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (main, tree) = (root.join("shop"), root.join("trees/new-cart"));
        let git = |at: &Path, args: &[&str]| {
            let clean =
                ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"];
            assert!(
                std::process::Command::new("git").current_dir(at).args(clean).args(args).output().unwrap().status.success(),
                "{args:?}"
            );
        };
        std::fs::create_dir(&main).unwrap();
        git(&main, &["init", "-q"]);
        git(&main, &["commit", "-q", "--allow-empty", "-m", "x"]);
        git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
        assert_eq!((worktree(&tree), worktree(&main)), (Some(main.clone()), None));
        let liar = root.join("liar");
        std::fs::create_dir(&liar).unwrap();
        std::fs::copy(tree.join(".git"), liar.join(".git")).unwrap();
        assert_eq!(worktree(&liar), None);
    }

    #[test]
    fn a_temporary_folder_belongs_to_where_the_parent_works() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        assert!(is_temporary(&folder));
        let mut child = std::process::Command::new("/bin/sleep").arg("30").current_dir(&folder).spawn().unwrap();
        let mine = project(&std::env::current_dir().unwrap()).map(|p| worktree(&p).unwrap_or(p));
        let found = (owner(Some(child.id() as i32), &folder), owner(None, &folder));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(mine.is_some());
        assert_eq!(found, (mine.clone(), mine));
        assert_eq!(owner(None, Path::new("/private/tmp/nobody-is-here")), None);
    }

    #[test]
    fn finds_project_root() {
        let root = std::env::temp_dir().join(format!("gs-project-{}", std::process::id()));
        let nested = root.join("app/src");
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(project(&nested), None);
        std::fs::write(root.join("app/package.json"), "{}").unwrap();
        assert_eq!(project(&nested), Some(root.join("app")));
        std::fs::create_dir(root.join(".git")).unwrap();
        assert_eq!(project(&nested), Some(root.clone()));
        std::fs::remove_dir_all(root).unwrap();
    }
}

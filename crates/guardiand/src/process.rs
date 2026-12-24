//! Finds which project a process works for: process, working directory, parents, project root.
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::{Path, PathBuf};

const PROC_PIDTBSDINFO: c_int = 3;
const PROC_PIDVNODEPATHINFO: c_int = 9;
const VNODE_INFO_SIZE: usize = 152; // sizeof(struct vnode_info), before vip_path
const PATH_LEN: usize = 1024; // MAXPATHLEN
const BSD_INFO_SIZE: usize = 136; // sizeof(struct proc_bsdinfo)
const BSD_INFO_PPID: usize = 16; // offsetof(pbi_ppid)

unsafe extern "C" {
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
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
    if n <= 0 { return None; }
    // SAFETY: proc_pidpath terminates the string.
    Some(unsafe { CStr::from_ptr(b.as_ptr().cast::<c_char>()) }.to_string_lossy().into_owned())
}

pub fn parent(pid: i32) -> Option<i32> {
    let b = info::<BSD_INFO_SIZE>(pid, PROC_PIDTBSDINFO)?;
    Some(u32::from_ne_bytes(b[BSD_INFO_PPID..BSD_INFO_PPID + 4].try_into().ok()?) as i32)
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
        if dir.join(".git").exists() { return Some(dir.to_path_buf()); }
        if has_manifest(dir) { manifest = Some(dir.to_path_buf()); }
    }
    manifest
}

fn has_manifest(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut files| files.any(|f| f.is_ok_and(|f| f.file_name().to_str().is_some_and(guardian_registry::is_manifest))))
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

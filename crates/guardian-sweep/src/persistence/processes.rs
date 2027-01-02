//! The command lines of the processes of this person. Only the arguments are read, never what is in the environment,
//! and no command line leaves this crate: a report says only that a word it looked for is in one.
//!
//! Only macOS is asked. The fuzzer builds this crate on Linux too, where nothing is listed.

/// One running program.
pub struct Process {
    pub pid: i32,
    /// Its arguments, one after the other.
    pub command: String,
}

/// Those that this person may ask about, without this one.
pub fn running() -> Vec<Process> {
    #[cfg(target_os = "macos")]
    return mac::running();
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Process, parse};
    use std::ffi::{c_int, c_void};

    unsafe extern "C" {
        fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    }

    pub(super) fn running() -> Vec<Process> {
        // More room than macOS allows processes for one person.
        let mut pids = vec![0i32; 16_384];
        // SAFETY: the size is given in bytes and the kernel writes at most that many.
        let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * size_of::<i32>()) as c_int) };
        pids.truncate(n.max(0) as usize);
        let own = std::process::id() as i32;
        let mut buffer = vec![0u8; 1 << 20];
        pids.into_iter()
            .filter(|&p| p > 0 && p != own)
            .filter_map(|pid| Some(Process { pid, command: arguments(pid, &mut buffer)? }))
            .collect()
    }

    fn arguments(pid: i32, buffer: &mut [u8]) -> Option<String> {
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut size = buffer.len();
        // SAFETY: the name has three parts, and `size` says how much room the buffer has.
        let failed = unsafe { libc::sysctl(name.as_mut_ptr(), 3, buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
        (failed == 0).then(|| parse(&buffer[..size.min(buffer.len())]))?
    }
}

/// The number of arguments, the path of the program, zeros, the arguments and then the environment.
pub(super) fn parse(body: &[u8]) -> Option<String> {
    let (count, rest) = body.split_first_chunk::<4>()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let mut parts = rest.split(|&b| b == 0);
    let path = parts.next()?;
    let arguments = parts.skip_while(|p| p.is_empty()).take(count.min(256));
    let all: Vec<_> = std::iter::once(path).chain(arguments).map(String::from_utf8_lossy).collect();
    Some(all.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_is_not_read() {
        let mut body = 2i32.to_ne_bytes().to_vec();
        body.extend_from_slice(b"/bin/sh\0\0\0sh\0script.sh\0TOKEN=secret\0");
        assert_eq!(parse(&body).as_deref(), Some("/bin/sh sh script.sh"));
        for odd in [&b""[..], b"\x01", &[0xff, 0xff, 0xff, 0xff, 0]] {
            assert!(parse(odd).is_none_or(|c| !c.contains("secret")));
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn finds_processes_that_run() {
        let mut child = std::process::Command::new("/bin/sleep").arg("7.31415").spawn().unwrap();
        let found = running().into_iter().find(|p| p.pid == child.id() as i32);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(found.is_some_and(|p| p.command.ends_with("sleep 7.31415")));
    }
}

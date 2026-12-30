//! Runs a program of the person, without a shell, and reads what it says while it runs.

use std::{
    ffi::OsStr,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// More than any answer that is expected.
const MOST: u64 = 20 << 20;

/// `env` is everything the program gets to see of our surroundings.
pub(crate) fn run<V: AsRef<OsStr>>(
    program: &Path,
    args: &[&str],
    env: &[(&str, V)],
    folder: Option<&Path>,
    longest: Duration,
) -> io::Result<Ran> {
    let mut command = Command::new(program);
    command.args(args).env_clear().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (name, value) in env {
        command.env(name, value);
    }
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    let mut child = command.spawn()?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(pipe) = pipe {
                // What could be read until it failed is of use too.
                let _ = pipe.take(MOST).read_to_end(&mut all);
            }
            String::from_utf8_lossy(&all).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > longest {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::other(format!("{} did not answer", program.display())));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    Ok(Ran { code: status.code(), out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: [(&str, &str); 0] = [];

    #[test]
    fn a_long_answer_does_not_get_stuck() {
        let ran = run(Path::new("/usr/bin/head"), &["-c", "300000", "/dev/zero"], &NOTHING, None, Duration::from_secs(20)).unwrap();
        assert_eq!((ran.code, ran.out.len(), ran.err.as_str()), (Some(0), 300_000, ""));
    }

    #[test]
    fn a_program_is_not_waited_for_forever() {
        assert!(run(Path::new("/bin/sleep"), &["30"], &NOTHING, None, Duration::from_millis(100)).is_err());
    }
}

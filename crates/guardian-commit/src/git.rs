//! Runs `git` in one repository and reads what it says.

use std::{
    ffi::OsString,
    io::{self, Read as _, Write as _},
    path::PathBuf,
    process::{Command, Stdio},
};

pub struct Git {
    /// Where it runs. Git runs its hooks at the top of the repository.
    pub dir: PathBuf,
    /// Set on top of our own environment.
    pub env: Vec<(String, OsString)>,
}

impl Git {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), env: Vec::new() }
    }

    /// The output, cut at `limit`, and whether it was cut.
    pub(crate) fn read(&self, args: &[&str], input: Vec<u8>, limit: u64) -> io::Result<(Vec<u8>, bool)> {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(&self.dir)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Git may answer before it has read everything.
        let writer = child.stdin.take().map(|mut stdin| std::thread::spawn(move || stdin.write_all(&input)));
        let mut out = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            stdout.take(limit + 1).read_to_end(&mut out)?;
        }
        let cut = out.len() as u64 > limit;
        if cut {
            out.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
            let _ = child.kill();
        }
        let status = child.wait()?;
        let _ = writer.map(std::thread::JoinHandle::join);
        if !status.success() && !cut {
            return Err(io::Error::other(format!(
                "git {} failed",
                args.iter().find(|a| !a.starts_with('-') && !a.contains('=')).unwrap_or(&"")
            )));
        }
        Ok((out, cut))
    }

    /// The output as text, without the line break at the end.
    pub fn text(&self, args: &[&str]) -> io::Result<String> {
        let (out, _) = self.read(args, Vec::new(), 1 << 20)?;
        Ok(String::from_utf8_lossy(&out).trim_end().to_owned())
    }

    /// The folder that stands for the repository, the same for each of its worktrees.
    pub fn repository(&self) -> io::Result<String> {
        let common = self.text(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        Ok(common.strip_suffix("/.git").unwrap_or(&common).to_owned())
    }
}

//! How well this Mac and the tools on it are set up. Only reads files and asks programs of macOS, and changes nothing.
//!
//! Every check has a file of its own in `checks`, in the folder of its group. To add one, write that file and name it in
//! the list of the group.

mod checks {
    pub mod mac;
    pub mod sudo;
}
#[cfg(test)]
mod testing;

use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Good,
    /// Worth a change.
    Weak,
    /// Protection is missing, or can be taken away without anyone noticing.
    Bad,
    /// Could not be found out. Never shown as good.
    Unknown,
}

/// What a check found, in words for people.
#[derive(Serialize, Debug)]
pub struct Outcome {
    pub state: State,
    pub text: String,
    /// What to do about it. Empty if nothing.
    pub fix: &'static str,
}

impl Outcome {
    fn good(text: impl Into<String>) -> io::Result<Self> {
        Ok(Self { state: State::Good, text: text.into(), fix: "" })
    }
    fn weak(text: impl Into<String>, fix: &'static str) -> io::Result<Self> {
        Ok(Self { state: State::Weak, text: text.into(), fix })
    }
    fn bad(text: impl Into<String>, fix: &'static str) -> io::Result<Self> {
        Ok(Self { state: State::Bad, text: text.into(), fix })
    }
}

/// For an answer that nobody expected.
fn unclear<T>(what: &str) -> io::Result<T> {
    Err(io::Error::other(format!("{what} gave an answer that is not known")))
}

pub trait Check: Sync {
    /// Stable key.
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn why(&self) -> &'static str;
    /// The page of System Settings where a person can change it.
    fn pane(&self) -> Option<&'static str> {
        None
    }
    fn run(&self, mac: &Mac) -> io::Result<Outcome>;
}

/// Checks that belong together and need the same rights.
#[derive(Clone, Copy)]
pub struct Group {
    pub id: &'static str,
    checks: &'static [&'static dyn Check],
}

/// How administrator rights are given. Only root can read this, and agents must not learn about it.
pub const SUDO: Group = checks::sudo::GROUP;
/// Settings of macOS that every user can read.
pub const MAC: Group = checks::mac::GROUP;

/// The page of System Settings for a check.
pub fn pane(id: &str) -> Option<&'static str> {
    [SUDO, MAC].iter().flat_map(|g| g.checks).find(|c| c.id() == id)?.pane()
}

/// What a program said, on both of its channels.
struct Said {
    ok: bool,
    text: String,
}

/// Asks a program of macOS, by its full path and without a shell.
fn ask(program: &str, args: &[&str]) -> io::Result<Said> {
    const LONGEST: Duration = Duration::from_secs(5);
    let mut child = Command::new(program).args(args).env_clear().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let start = Instant::now();
    // The answers are short, so they fit into the pipe while nobody reads.
    while child.try_wait()?.is_none() {
        if start.elapsed() > LONGEST {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::other(format!("{program} did not answer")));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = child.wait_with_output()?;
    let text = [out.stdout, out.stderr].iter().map(|t| String::from_utf8_lossy(t).trim().to_owned()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    Ok(Said { ok: out.status.success(), text })
}

/// Where to look. Tests use a folder and answers of their own.
pub struct Mac {
    root: PathBuf,
    ask: fn(&str, &[&str]) -> io::Result<Said>,
}

impl Mac {
    pub fn this() -> Self {
        Self { root: "/".into(), ask }
    }
    fn path(&self, absolute: &Path) -> PathBuf {
        self.root.join(absolute.strip_prefix("/").unwrap_or(absolute))
    }
    /// `None` if there is no such file.
    fn read(&self, absolute: &str) -> io::Result<Option<String>> {
        match fs::read(self.path(Path::new(absolute))) {
            Ok(text) => Ok(Some(String::from_utf8_lossy(&text).into_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn ask(&self, program: &str, args: &[&str]) -> io::Result<Said> {
        (self.ask)(program, args)
    }
}

#[derive(Serialize, Debug)]
pub struct Finding {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    /// Whether System Settings has a page for it.
    pub pane: bool,
    #[serde(flatten)]
    pub outcome: Outcome,
}

pub fn look(mac: &Mac, group: Group) -> Vec<Finding> {
    let find = |c: &'static dyn Check| Finding {
        id: c.id(),
        group: group.id,
        title: c.title(),
        why: c.why(),
        pane: c.pane().is_some(),
        outcome: c.run(mac).unwrap_or_else(|e| Outcome { state: State::Unknown, text: format!("This could not be checked: {e}."), fix: "" }),
    };
    // Most of the time goes into waiting for programs.
    std::thread::scope(|s| {
        let all: Vec<_> = group.checks.iter().map(|c| s.spawn(move || find(*c))).collect();
        all.into_iter().filter_map(|t| t.join().ok()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_has_words_and_a_key_of_its_own() {
        let all: Vec<_> = [SUDO, MAC].iter().flat_map(|g| g.checks.iter().map(|c| (g.id, *c))).collect();
        for (i, (group, c)) in all.iter().enumerate() {
            assert!(c.id().starts_with(group) && !c.title().is_empty() && c.why().ends_with('.'), "{}", c.id());
            assert!(all[..i].iter().all(|(_, o)| o.id() != c.id()));
            assert!(c.pane().is_none_or(|p| p.starts_with("x-apple.systempreferences:")));
        }
    }

    #[test]
    fn a_program_is_asked_without_waiting_forever() {
        let said = ask("/bin/echo", &["a", "$HOME"]).unwrap();
        assert!(said.ok && said.text == "a $HOME");
        assert!(ask("/usr/bin/false", &[]).is_ok_and(|s| !s.ok) && ask("/gone", &[]).is_err());
        assert!(ask("/bin/sleep", &["30"]).is_err());
    }
}

//! How well this Mac and the tools on it are set up. Only reads files and asks programs of macOS, and changes nothing.
//! For some settings it also tells how a file would have to change (see [`edit`]).
//!
//! Every check has a file of its own in `checks`, in the folder of its group. To add one, write that file and name it in
//! the list of the group.

mod checks {
    pub mod editors;
    pub mod git;
    pub mod mac;
    pub mod sudo;
    pub mod tools;
}
pub mod early;
pub mod edit;
#[cfg(test)]
mod testing;

use early::{Early, Release};
use edit::{Change, Edit, Shown};
use serde::Serialize;
use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    io::{self, Read},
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
    pub fix: Cow<'static, str>,
}

impl Outcome {
    fn good(text: impl Into<String>) -> io::Result<Self> {
        Ok(Self { state: State::Good, text: text.into(), fix: "".into() })
    }
    fn weak(text: impl Into<String>, fix: impl Into<Cow<'static, str>>) -> io::Result<Self> {
        Ok(Self { state: State::Weak, text: text.into(), fix: fix.into() })
    }
    fn bad(text: impl Into<String>, fix: impl Into<Cow<'static, str>>) -> io::Result<Self> {
        Ok(Self { state: State::Bad, text: text.into(), fix: fix.into() })
    }
    /// For what is there, although it cannot be told whether that is fine.
    fn unknown(text: impl Into<String>) -> io::Result<Self> {
        Ok(Self { state: State::Unknown, text: text.into(), fix: "".into() })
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
    /// Whether there is something to check, such as a tool that is installed. `look` leaves out the others.
    fn applies(&self, _: &Mac) -> bool {
        true
    }
    fn run(&self, mac: &Mac) -> io::Result<Outcome>;
    /// What a person gives up by following the advice. Empty if nothing worth telling.
    fn caveat(&self) -> &'static str {
        ""
    }
    /// What the app can change to fix it. Only for a setting that a person can take back without harm.
    fn edits(&self, _: &Mac) -> Vec<Edit> {
        Vec::new()
    }
    /// How to use this version although the tool still waits. `None` if it does not, or gets its packages elsewhere.
    fn early(&self, _: &Mac, _: &Release) -> io::Result<Option<Early>> {
        Ok(None)
    }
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
/// How the package managers of a person are set up. Needs a `Mac` with a home folder.
pub const TOOLS: Group = checks::tools::GROUP;
/// How Git treats folders that others wrote. Needs a `Mac` with a home folder.
pub const GIT: Group = checks::git::GROUP;
/// How the editors of a person treat code of others. Needs a `Mac` with a home folder.
pub const EDITORS: Group = checks::editors::GROUP;
/// The groups about the settings of a person, which the app may offer to fix.
const PERSONAL: [Group; 3] = [TOOLS, GIT, EDITORS];

/// The wait before new versions that tools should have, if the person chose none.
pub const USUAL_WAIT: u32 = 7;

/// What a person can read about their own Mac: macOS, and the package managers, Git and editors they use. `wait` is in days,
/// the one that the person chose for Guardian Shield.
pub fn mine(home: &Path, wait: u32) -> Vec<Finding> {
    let mac = Mac::of(home, wait);
    let own = PERSONAL.into_iter().flat_map(|group| look(&mac, group));
    look(&Mac::this(), MAC).into_iter().chain(own).collect()
}

/// The check with this key, with its group, among those about the settings of a person.
fn personal(id: &str) -> Option<(Group, &'static dyn Check)> {
    PERSONAL.into_iter().flat_map(|group| group.checks.iter().map(move |c| (group, *c))).find(|(_, c)| c.id() == id)
}

/// What has to change in the files of a person to fix this, and how that is shown. Empty if the app cannot do it.
pub fn fix(home: &Path, wait: u32, id: &str) -> (Vec<Change>, Vec<Shown>) {
    let mac = Mac::of(home, wait);
    personal(id).map(|(_, c)| edit::plan(&mac, c)).unwrap_or_default()
}

/// One check of what a person can read.
pub fn again(home: &Path, wait: u32, id: &str) -> Option<Finding> {
    let mac = Mac::of(home, wait);
    personal(id).filter(|(_, c)| c.applies(&mac)).map(|(group, c)| find(&mac, group, c))
}

/// The page of System Settings for a check.
pub fn pane(id: &str) -> Option<&'static str> {
    [SUDO, MAC].into_iter().chain(PERSONAL).flat_map(|g| g.checks).find(|c| c.id() == id)?.pane()
}

/// Where a program of the person with this home folder is, with links followed. `None` if it is not installed.
pub fn program(home: &Path, name: &str) -> Option<PathBuf> {
    Mac::of(home, USUAL_WAIT).program(name)
}

/// What a program said, on both of its channels.
struct Said {
    ok: bool,
    text: String,
}

/// Asks a program of macOS, by its full path and without a shell.
fn ask(program: &str, args: &[&str]) -> io::Result<Said> {
    const LONGEST: Duration = Duration::from_secs(5);
    let mut child =
        Command::new(program).args(args).env_clear().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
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
    let text = [out.stdout, out.stderr]
        .iter()
        .map(|t| String::from_utf8_lossy(t).trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Said { ok: out.status.success(), text })
}

/// The folders where programs are usually installed. Apps are started without the PATH of a terminal.
const PROGRAMS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
const OWN_PROGRAMS: [&str; 8] =
    [".local/bin", ".volta/bin", ".bun/bin", "Library/pnpm", "Library/pnpm/bin", ".cargo/bin", ".npm-global/bin", ".yarn/bin"];

/// Where to look. Tests use a folder and answers of their own.
pub struct Mac {
    root: PathBuf,
    ask: fn(&str, &[&str]) -> io::Result<Said>,
    /// The home folder of a person. `None` if only the system is looked at.
    home: Option<PathBuf>,
    /// The folders that programs are looked for in.
    programs: Vec<PathBuf>,
    /// Files as they would be after a change, to check that before it is made.
    changed: HashMap<PathBuf, String>,
    /// How many days a tool should wait before it takes a new version.
    wait: u32,
}

impl Mac {
    /// The system only.
    pub fn this() -> Self {
        Self { root: "/".into(), ask, home: None, programs: Vec::new(), changed: HashMap::new(), wait: USUAL_WAIT }
    }
    /// The system, and what the person with this home folder has set up.
    pub fn of(home: &Path, wait: u32) -> Self {
        let mut programs: Vec<_> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        programs.extend(PROGRAMS.map(PathBuf::from));
        programs.extend(OWN_PROGRAMS.map(|p| home.join(p)));
        // A relative entry would depend on the folder that we happen to be in.
        programs.retain(|p| p.is_absolute());
        Self { home: Some(home.to_owned()), programs, wait: if wait == 0 { USUAL_WAIT } else { wait }, ..Self::this() }
    }
    fn path(&self, absolute: &Path) -> PathBuf {
        self.root.join(absolute.strip_prefix("/").unwrap_or(absolute))
    }
    /// A path in the home folder.
    fn home(&self, relative: &str) -> Option<PathBuf> {
        Some(self.home.as_ref()?.join(relative))
    }
    fn has(&self, relative: &str) -> bool {
        self.home(relative).is_some_and(|p| self.path(&p).exists())
    }
    /// The file behind a program, with links followed. It is where it really is, so it is not passed to `path` again.
    fn program(&self, name: &str) -> Option<PathBuf> {
        self.programs.iter().filter_map(|dir| fs::canonicalize(self.path(&dir.join(name))).ok()).find(|p| p.is_file())
    }
    /// `None` if there is no such file.
    fn read(&self, absolute: impl AsRef<Path>) -> io::Result<Option<String>> {
        match self.changed.get(absolute.as_ref()) {
            Some(text) => Ok(Some(text.clone())),
            None => read(&self.path(absolute.as_ref())),
        }
    }
    /// Like [`Self::read`], but an error for a file that is larger than one of its kind can sensibly be.
    fn read_most(&self, absolute: &Path, most: u64) -> io::Result<Option<String>> {
        if let Some(text) = self.changed.get(absolute) {
            return Ok(Some(text.clone()));
        }
        let file = match fs::File::open(self.path(absolute)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            file => file?,
        };
        let mut bytes = Vec::new();
        file.take(most + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > most {
            return Err(io::Error::other("a settings file is too large to read"));
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }
    /// `None` if there is no such file, or no home folder.
    fn read_home(&self, relative: &str) -> io::Result<Option<String>> {
        self.home(relative).map_or(Ok(None), |p| self.read(p))
    }
    fn ask(&self, program: &str, args: &[&str]) -> io::Result<Said> {
        (self.ask)(program, args)
    }
}

fn read(file: &Path) -> io::Result<Option<String>> {
    match fs::read(file) {
        Ok(text) => Ok(Some(String::from_utf8_lossy(&text).into_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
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
    /// What a change costs, for a finding that asks for one.
    #[serde(skip_serializing_if = "str::is_empty")]
    pub caveat: &'static str,
    /// What the app changes to fix it, if it can.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Shown>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

fn find(mac: &Mac, group: Group, c: &dyn Check) -> Finding {
    let outcome =
        c.run(mac).unwrap_or_else(|e| Outcome { state: State::Unknown, text: format!("This could not be checked: {e}."), fix: "".into() });
    let wrong = matches!(outcome.state, State::Weak | State::Bad);
    let changes = if wrong { edit::plan(mac, c).1 } else { Vec::new() };
    let caveat = if wrong { c.caveat() } else { "" };
    Finding { id: c.id(), group: group.id, title: c.title(), why: c.why(), pane: c.pane().is_some(), caveat, changes, outcome }
}

pub fn look(mac: &Mac, group: Group) -> Vec<Finding> {
    // Most of the time goes into waiting for programs.
    std::thread::scope(|s| {
        let all: Vec<_> = group.checks.iter().filter(|c| c.applies(mac)).map(|c| s.spawn(move || find(mac, group, *c))).collect();
        all.into_iter().filter_map(|t| t.join().ok()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_has_words_and_a_key_of_its_own() {
        let all: Vec<_> = [SUDO, MAC].into_iter().chain(PERSONAL).flat_map(|g| g.checks.iter().map(move |c| (g.id, *c))).collect();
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

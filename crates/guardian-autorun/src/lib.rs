//! What starts by itself in a project that is opened: tasks of editors, hooks of coding agents, servers they start.
//! Everything is listed. A few shapes that attacks have used are warned about, which is a guess: a command can be
//! harmful and look ordinary.
//!
//! It runs as the person, only reads files and runs no program, also not `git`. Whoever wrote a folder wrote what is read
//! here, so sizes and depths have limits and nothing in it is followed out of its repository.
//!
//! Every kind of file has a module in `sources`, and every shape that warns one in `warnings`. Nothing that comes out of
//! this crate holds a command as written: it is masked, shortened and its control characters are made visible.

mod entry;
mod files;
mod fingerprint;
mod json;
mod runs;
mod shell;
mod show;
mod sources;
#[cfg(test)]
mod tests;
mod walk;
mod warnings;

pub use entry::Trigger;
pub use show::visible;

use entry::Entry;
use serde::Serialize;
use sources::Source;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// A shape that attacks have used.
    Warning,
    /// Runs by itself. Nothing is said about whether it is good.
    Listed,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub rule: &'static str,
    pub reason: String,
}

/// One thing that runs by itself.
#[derive(Serialize, Debug, Clone)]
pub struct Item {
    pub state: State,
    pub source: &'static str,
    pub trigger: Trigger,
    pub file: PathBuf,
    /// From 1.
    pub line: usize,
    /// What it is, such as `PreToolUse hook`.
    pub title: String,
    /// Masked and shortened, to be shown.
    pub command: String,
    /// The files that it names and that were looked at.
    pub runs: Vec<String>,
    pub warnings: Vec<Warning>,
    /// Of what it is, what it says and what the files it runs hold. It changes when any of these does.
    pub fingerprint: String,
}

/// Entries of one file that are looked at.
const MOST_ENTRIES: usize = 200;

/// A file that was not looked at, and why.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unread {
    pub file: PathBuf,
    pub why: String,
}

#[derive(Serialize, Debug, Default)]
pub struct Report {
    /// Warnings first.
    pub items: Vec<Item>,
    pub unread: Vec<Unread>,
    /// How many folders were looked at.
    pub folders: usize,
    /// There were too many folders to look at all of them.
    pub cut_short: bool,
}

impl Report {
    pub fn warnings(&self) -> usize {
        self.items.iter().filter(|i| i.state == State::Warning).count()
    }
}

/// Looks through the projects in and below these folders. `home` is the home folder of the person.
pub fn look(folders: &[PathBuf], home: &Path) -> Report {
    // As the folders are written, without the links on the way.
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
    let mut look = Look::new(&home);
    for folder in walk::apart(folders) {
        let walked = walk::walk(&folder, &home, &mut look.report.unread, |at, unread| {
            for &source in sources::ALL {
                for file in source.places().iter().flat_map(|place| walk::matching(at, place)) {
                    let project = files::Project { folder: at.path.clone(), within: at.boundary().to_owned() };
                    look.items.file(source, &project, &file, unread);
                }
            }
        });
        look.report.folders += walked.folders;
        look.report.cut_short |= walked.cut_short;
    }
    look.done()
}

/// For the fuzzer: every reader and rule on made-up text. No file is touched.
#[doc(hidden)]
pub fn read_any(body: &[u8]) {
    let (text, nowhere) = (files::decode(body), Path::new("/nowhere"));
    let script = |name: &str| runs::Run {
        named: name.into(),
        path: nowhere.join(name),
        run: true,
        interpreted: true,
        by_shell: false,
        content: runs::Content::File { bytes: body.to_vec(), size: body.len() as u64 },
    };
    for &source in sources::ALL {
        for place in source.places() {
            let path = nowhere.join(place.replace('*', "x"));
            let file = sources::File { path: &path, folder: nowhere, text: &text };
            for entry in source.read(&file).unwrap_or_default() {
                let commands = runs::commands(&entry);
                let seen = warnings::Seen { entry: &entry, commands: &commands, runs: &[], home: nowhere };
                let _ = warnings::all(&seen).count();
                show::command(&entry.command.text());
            }
        }
    }
    let entry = Entry {
        source: "fuzz",
        trigger: Trigger::Agent,
        file: nowhere.join(".claude/settings.json"),
        line: 1,
        title: String::new(),
        command: entry::Command::Shell(text.clone()),
        written: text,
        folder: nowhere.to_owned(),
    };
    let runs = [script("a.sh"), script("a.js")];
    let commands = runs::commands(&entry);
    let _ = warnings::all(&warnings::Seen { entry: &entry, commands: &commands, runs: &runs, home: nowhere }).count();
    show::command(&entry.command.text());
}

struct Look {
    items: Items,
    report: Report,
}

/// What is found while looking.
struct Items {
    home: PathBuf,
    found: Vec<Item>,
}

impl Look {
    fn new(home: &Path) -> Self {
        Self { items: Items { home: home.to_owned(), found: Vec::new() }, report: Report::default() }
    }

    fn done(self) -> Report {
        let Self { items, mut report } = self;
        report.items = items.found;
        report.items.sort_by(|a, b| (a.state, a.trigger, &a.file, a.line, &a.title).cmp(&(b.state, b.trigger, &b.file, b.line, &b.title)));
        let mut seen = BTreeSet::new();
        report.items.retain(|i| seen.insert((i.file.clone(), i.line, i.title.clone(), i.fingerprint.clone())));
        report.unread.sort();
        report.unread.dedup();
        report
    }
}

impl Items {
    fn file(&mut self, source: &'static dyn Source, project: &files::Project, path: &Path, unread: &mut Vec<Unread>) {
        let text = match files::settings(path, &project.within) {
            Ok(Some(text)) => text,
            Ok(None) => return,
            Err(refused) => {
                if let Some((entry, warning)) = warnings::unreadable::refused(source.id(), path, &refused) {
                    self.add(project, entry, vec![warning]);
                }
                unread.push(Unread { file: path.to_owned(), why: refused.to_string() });
                return;
            }
        };
        let file = sources::File { path, folder: &project.folder, text: &text };
        match source.read(&file) {
            Some(mut entries) => {
                // Many harmless ones in front must not hide the one that matters.
                if entries.len() > MOST_ENTRIES {
                    let (entry, warning) = warnings::unreadable::too_many(source.id(), path);
                    self.add(project, entry, vec![warning]);
                    entries.truncate(MOST_ENTRIES);
                    unread.push(Unread { file: path.to_owned(), why: format!("Only its first {MOST_ENTRIES} entries were looked at.") });
                }
                entries.into_iter().for_each(|e| self.add(project, e, Vec::new()));
            }
            None => {
                if let Some((entry, warning)) = warnings::unreadable::unparsed(source.id(), path, &text) {
                    self.add(project, entry, vec![warning]);
                }
                unread.push(Unread { file: path.to_owned(), why: "It does not read as what it should be.".into() });
            }
        }
    }

    /// Looks at the files it runs, asks every rule and keeps what is to be shown.
    fn add(&mut self, project: &files::Project, entry: Entry, mut warnings: Vec<Warning>) {
        let commands = runs::commands(&entry);
        let runs = runs::of(&entry, &commands, project, &self.home);
        let seen = warnings::Seen { entry: &entry, commands: &commands, runs: &runs, home: &self.home };
        warnings.extend(warnings::all(&seen));
        let fingerprint = fingerprint::of(&entry, &runs);
        self.found.push(Item {
            state: if warnings.is_empty() { State::Listed } else { State::Warning },
            source: entry.source,
            trigger: entry.trigger,
            line: entry.line,
            title: show::title(&entry.title),
            command: show::command(&entry.command.text()),
            runs: runs.iter().filter(|r| !r.content.is_outside()).map(|r| visible(&r.named)).collect(),
            file: entry.file,
            warnings,
            fingerprint,
        });
    }
}

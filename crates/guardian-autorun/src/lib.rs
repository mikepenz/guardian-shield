//! What starts by itself: in a project that is opened, tasks of editors, hooks of coding agents, servers they start and
//! what Git runs, and on the Mac also launch items, cron jobs and shell profiles. Everything is listed, of the profiles only
//! what is warned about. A few shapes that attacks have used are warned about, which is a guess: a command can be harmful
//! and look ordinary.
//!
//! It runs as the person and only reads files. The one program it runs is `plutil`, for launch items, and it never runs
//! `git`. Whoever wrote a folder wrote what is read here, so sizes and depths have limits and nothing in a project is
//! followed out of its repository.
//!
//! Every kind of file has a module in `sources`, and every shape that warns one in `warnings`. Nothing that comes out of
//! this crate holds a command as written: it is masked, shortened and its control characters are made visible.

mod entry;
mod files;
mod fingerprint;
mod home;
mod json;
mod runs;
mod shell;
mod show;
mod sources;
#[cfg(test)]
mod tests;
mod usual;
mod walk;
mod warnings;

pub use entry::Trigger;
pub use home::Machine;
pub use show::visible;

use entry::{Entry, Scope};
use serde::Serialize;
use sources::{Source, git};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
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
    /// What it is, if many projects have it like this. Never set with a warning.
    pub usual: Option<&'static str>,
    /// The main repository it is in, which worktrees count as.
    pub repository: Option<PathBuf>,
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
    look.projects(folders, &mut git::Seen::default());
    look.done()
}

/// Looks at what the person and the Mac run by themselves, and through these projects.
pub fn look_with(folders: &[PathBuf], machine: &Machine) -> Report {
    let home = std::fs::canonicalize(&machine.home).unwrap_or_else(|_| machine.home.clone());
    let mut look = Look::new(&home);
    let mut seen = git::Seen::default();
    look.items.own.clone_from(&machine.own);
    look.machine(machine, &home, &mut seen);
    look.projects(folders, &mut seen);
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
    let _ = home::plist::parse(&text);
    let places = sources::ALL.iter().flat_map(|&source| source.places().iter().map(move |place| (source, *place)));
    let places = places.chain([(sources::CLAUDE_JSON, ".claude.json")]);
    for (source, place) in places {
        let path = nowhere.join(place.replace('*', "x"));
        for scope in [Scope::Project, Scope::Home] {
            let file = sources::File { path: &path, folder: nowhere, within: nowhere, scope, text: &text };
            for entry in source.read(&file).unwrap_or_default() {
                let commands = runs::commands(&entry);
                let seen = warnings::Seen { entry: &entry, commands: &commands, runs: &[], home: nowhere, within: nowhere };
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
        written: text.clone(),
        folder: nowhere.to_owned(),
        name: Some("core.sshcommand".into()),
        scope: Scope::Project,
    };
    for entry in home::cron::read(&text, nowhere).into_iter().chain(home::shell_profiles::read(nowhere, &text, nowhere)) {
        let _ = (runs::commands(&entry), show::command(&entry.command.text()));
    }
    for setting in guardian_format::gitconfig::read(&text).entries {
        let _ = (sources::git::of(&setting), setting.include());
    }
    let runs = [script("a.sh"), script("a.js")];
    let commands = runs::commands(&entry);
    let seen = warnings::Seen { entry: &entry, commands: &commands, runs: &runs, home: nowhere, within: nowhere };
    let _ = (warnings::all(&seen).count(), usual::of(&seen));
    show::command(&entry.command.text());
}

struct Look {
    items: Items,
    report: Report,
}

/// What is found while looking.
struct Items {
    home: PathBuf,
    /// Lines of settings that Guardian Shield wrote.
    own: Vec<String>,
    found: Vec<Item>,
}

impl Look {
    fn new(home: &Path) -> Self {
        Self { items: Items { home: home.to_owned(), own: Vec::new(), found: Vec::new() }, report: Report::default() }
    }

    fn projects(&mut self, folders: &[PathBuf], seen: &mut git::Seen) {
        let Self { items, report } = self;
        let home = items.home.clone();
        let mut mains = HashMap::<PathBuf, Option<PathBuf>>::new();
        for folder in walk::apart(folders) {
            // Git also takes a repository from above the folder that is looked at.
            let above = walk::above(&folder, &home);
            if let Some(repository) = above.as_deref().and_then(git::dot_git) {
                items.git(&repository, seen, &mut report.unread);
            }
            let walked = walk::walk(&folder, &home, &mut report.unread, |at, unread| {
                if let Some(repository) = git::at(at) {
                    items.git(&repository, seen, unread);
                }
                let main = at.repository.as_deref().and_then(|root| {
                    let main = || git::dot_git(root).map(|r| r.main().to_owned());
                    mains.entry(root.to_owned()).or_insert_with(main).clone()
                });
                let before = items.found.len();
                for &source in sources::ALL {
                    for file in source.places().iter().flat_map(|place| walk::matching(at, place)) {
                        let project = files::Project { folder: at.path.clone(), within: at.boundary().to_owned() };
                        items.file(source, &project, &file, unread);
                    }
                }
                items.found[before..].iter_mut().for_each(|i| i.repository.clone_from(&main));
            });
            report.folders += walked.folders;
            report.cut_short |= walked.cut_short;
        }
    }

    /// What is not part of any project.
    fn machine(&mut self, machine: &Machine, home: &Path, seen: &mut git::Seen) {
        let Self { items, report } = self;
        // The person's own files may name and link to files anywhere.
        let own = files::Project { folder: home.to_owned(), within: PathBuf::from("/") };
        for (source, place) in home::agents::places() {
            for file in walk::below(home, &place) {
                items.file(source, &own, &file, &mut report.unread);
            }
        }
        let mut found = Vec::new();
        git::global(home, seen, &mut found, &mut report.unread);
        found.into_iter().for_each(|(project, entry, warnings)| items.add(&project, entry, warnings));
        for folder in std::iter::once(&home.join("Library/LaunchAgents")).chain(&machine.launch) {
            for file in home::launch::files(folder) {
                items.launch_item(&own, &file, &mut report.unread);
            }
        }
        for entry in machine.crontab.iter().flat_map(|text| home::cron::read(text, home)) {
            items.add(&own, entry, Vec::new());
        }
        let profiles = home::shell_profiles::files(home);
        // What a profile reads in is looked at line by line itself.
        let followed: HashSet<PathBuf> = profiles.iter().filter_map(|(path, _)| std::fs::canonicalize(path).ok()).collect();
        for (path, text) in &profiles {
            for entry in home::shell_profiles::read(path, text, home) {
                items.if_warned(&own, entry, &followed);
            }
        }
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
    fn git(&mut self, repository: &git::Repository, seen: &mut git::Seen, unread: &mut Vec<Unread>) {
        let mut found = Vec::new();
        git::look(repository, &self.home, seen, &mut found, unread);
        for (project, entry, warnings) in found {
            self.add(&project, entry, warnings);
            self.found.last_mut().into_iter().for_each(|i| i.repository = Some(repository.main().to_owned()));
        }
    }

    fn launch_item(&mut self, project: &files::Project, path: &Path, unread: &mut Vec<Unread>) {
        let mut refuse = |why: String| unread.push(Unread { file: path.to_owned(), why });
        let bytes = match files::load(path, files::SETTINGS + 1, &project.within) {
            Ok(Some(loaded)) if loaded.size <= files::SETTINGS => loaded.bytes,
            Ok(Some(_)) => return refuse("It is too large to be read.".into()),
            Ok(None) => return,
            Err(refused) => return refuse(refused.to_string()),
        };
        match home::launch::read(path, &bytes, &self.home) {
            Some(entries) => entries.into_iter().for_each(|e| self.add(project, e, Vec::new())),
            None => refuse("It does not read as a property list.".into()),
        }
    }

    fn file(&mut self, source: &'static dyn Source, project: &files::Project, path: &Path, unread: &mut Vec<Unread>) {
        let text = match files::settings_up_to(path, &project.within, source.most()) {
            Ok(Some(text)) => text,
            Ok(None) => return,
            Err(refused) => {
                // A file that grows with use says nothing by being large.
                let told = || warnings::unreadable::refused(source.id(), path, &refused);
                if let Some((entry, warning)) = (source.most() == files::SETTINGS).then(told).flatten() {
                    self.add(project, entry, vec![warning]);
                }
                unread.push(Unread { file: path.to_owned(), why: refused.to_string() });
                return;
            }
        };
        // Also when the home folder itself is looked through as a project.
        let scope = if project.folder == self.home { Scope::Home } else { Scope::Project };
        let file = sources::File { path, folder: &project.folder, within: &project.within, scope, text: &text };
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
    fn add(&mut self, project: &files::Project, entry: Entry, warnings: Vec<Warning>) {
        let (item, _) = self.judged(project, entry, warnings, &HashSet::new());
        self.found.push(item);
    }

    /// Keeps it only if a rule warns. `elsewhere` are files that are looked at on their own.
    fn if_warned(&mut self, project: &files::Project, entry: Entry, elsewhere: &HashSet<PathBuf>) {
        let (item, warned) = self.judged(project, entry, Vec::new(), elsewhere);
        if warned {
            self.found.push(item);
        }
    }

    fn judged(&self, project: &files::Project, entry: Entry, mut warnings: Vec<Warning>, elsewhere: &HashSet<PathBuf>) -> (Item, bool) {
        let commands = runs::commands(&entry);
        let mut runs = runs::of(&entry, &commands, project, &self.home);
        if !elsewhere.is_empty() {
            runs.retain(|r| !std::fs::canonicalize(&r.path).is_ok_and(|p| elsewhere.contains(&p)));
        }
        let seen = warnings::Seen { entry: &entry, commands: &commands, runs: &runs, home: &self.home, within: &project.within };
        warnings.extend(warnings::all(&seen));
        let usual = warnings.is_empty().then(|| usual::own::look(&entry.written, &self.own).or_else(|| usual::of(&seen))).flatten();
        let fingerprint = fingerprint::of(&entry, &runs);
        let warned = !warnings.is_empty();
        let item = Item {
            state: if warned { State::Warning } else { State::Listed },
            source: entry.source,
            trigger: entry.trigger,
            line: entry.line,
            title: show::title(&entry.title),
            command: show::command(&entry.command.text()),
            runs: runs.iter().filter(|r| !r.content.is_outside()).map(|r| visible(&r.named)).collect(),
            file: entry.file,
            warnings,
            usual,
            repository: None,
            fingerprint,
        };
        (item, warned)
    }
}

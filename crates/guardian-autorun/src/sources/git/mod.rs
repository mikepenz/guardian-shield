//! Git: what its settings and hooks run, in a repository and in one that lies inside another. `git` is never run, as the
//! settings of a folder can make it run a program by itself.

mod config;
mod hooks;
mod husky;
mod keys;
mod layout;

pub use keys::of;
pub use layout::{Repository, at, dot_git, is_bare};

use crate::{
    Unread, Warning,
    entry::{Entry, Scope, Trigger},
    files::Project,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// What was found of Git, with where it was found.
pub type Found = (Project, Entry, Vec<Warning>);

/// What was read already, as the worktrees of a repository share most of it.
#[derive(Default)]
pub struct Seen {
    files: HashSet<PathBuf>,
}

impl Seen {
    /// Whether this is the first time.
    fn first(&mut self, path: &Path) -> bool {
        self.files.insert(path.to_owned())
    }
}

/// An entry of Git, which runs in `folder`.
fn entry(repository: &Repository, file: &Path, line: usize, title: String, command: crate::entry::Command) -> Entry {
    Entry {
        source: "git",
        trigger: Trigger::Git,
        file: file.to_owned(),
        line,
        title,
        command,
        written: String::new(),
        folder: repository.work.clone(),
        name: None,
        scope: match repository {
            r if r.global => Scope::Home,
            r if r.embedded => Scope::Embedded,
            _ => Scope::Project,
        },
    }
}

/// The settings of the person and the hooks they name for every repository.
pub fn global(home: &Path, seen: &mut Seen, found: &mut Vec<Found>, unread: &mut Vec<Unread>) {
    let at = home.to_owned();
    let person = Repository { work: at.clone(), gitdir: at.clone(), common: at, embedded: false, global: true };
    // In the order Git reads them: what is said last counts.
    let files = [home.join(".config/git/config"), home.join(".gitconfig")];
    let settings = config::read_files(&person, &files, home, seen, found, unread);
    // A relative folder means one in each repository, which is looked at there.
    let set = settings.hooks.filter(|path| path.starts_with('/') || path.starts_with("~/"));
    if let Some(at) = set {
        hooks::shared(&person, &hooks::folder(&person, &at, home), seen, found, unread);
    }
}

pub fn look(repository: &Repository, home: &Path, seen: &mut Seen, found: &mut Vec<Found>, unread: &mut Vec<Unread>) {
    let settings = config::read(repository, home, seen, found, unread);
    hooks::find(repository, &settings, home, seen, found, unread);
}

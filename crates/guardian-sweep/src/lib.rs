//! Looks whether what turned out to be malware is still on this Mac.
//!
//! It runs as the person who is logged in, never as root. It only reads, runs no program and does not follow links.
//! Nothing is moved, deleted, changed or stopped.
//!
//! What it finds is named by name and version only. Which of them are malware, the service tells from the advisories it
//! has, on this Mac. Each ecosystem has a module of its own in [`copies`], which knows where its copies can lie.

mod copies;
mod report;
mod service;
mod walk;

pub use report::{Answer, Checked, Hit, Known, Level, Malware, Pin, Place, Report};
pub use service::{known, match_pins};

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Where to look besides the project folders.
pub struct Places {
    pub home: PathBuf,
    /// What stands for `/`, so that a test can have one of its own.
    pub system: PathBuf,
}

impl Places {
    pub fn of(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into(), system: "/".into() }
    }
}

/// One copy of one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Copy {
    pub ecosystem: &'static str,
    pub package: String,
    pub version: String,
    /// In a download cache, so nothing says that it ran here.
    pub cached: bool,
}

/// All that is there, before it is known which of it is malware.
pub struct Collected {
    /// By the path and what it is, as one path can be read for more than one name.
    copies: BTreeMap<(PathBuf, String), Copy>,
    locked: Vec<guardian_import::Item>,
    unreadable: BTreeSet<PathBuf>,
    unsearched: BTreeSet<PathBuf>,
    folders: Vec<PathBuf>,
}

/// Every installed and cached copy below `folders` and in the usual places, and what the lockfiles below `folders` name.
pub fn collect(places: &Places, folders: &[PathBuf], stop: &AtomicBool) -> Collected {
    // A folder that a person names, or a link to one, counts as the folder it is.
    let folders: BTreeSet<PathBuf> = folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).filter(|f| f.is_dir()).collect();
    let folders: Vec<PathBuf> = folders.into_iter().collect();
    let found = walk::walk(places, &folders, stop);
    let locked = guardian_import::projects(&folders, stop, &|_| {}).items;
    Collected { copies: found.copies, locked, unreadable: found.unreadable, unsearched: found.unsearched, folders }
}

/// Every reader of what others wrote, for the fuzzer.
#[doc(hidden)]
pub fn read_any(body: &[u8]) {
    copies::ALL.iter().for_each(|c| c.read_any(body));
}

/// Without what would move the cursor or change colors where it is printed, as a folder can have any name.
pub fn shown(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

fn text(path: &Path) -> String {
    shown(&path.to_string_lossy())
}

#[cfg(test)]
mod tests;

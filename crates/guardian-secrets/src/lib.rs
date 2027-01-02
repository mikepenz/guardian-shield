//! Secrets lying in plain text in a home folder, and how to move them into a password manager.
//! Only reads files and runs no program. The one thing that changes files is taking a secret out of conversations with
//! AI agents, which a person asks for.
//!
//! Every kind of place has a file of its own in `sources`. To add one, write that file and name it in `ALL`.
//! [`within_reach`] ranks what is found, for when malware may have read it, and adds the sign-ins that keep their secrets
//! elsewhere, of which it only looks whether they are there.
//!
//! Nothing that comes out of this crate holds a secret: what is kept of one is a masked hint. Only the look through
//! `conversations` with AI agents holds the values found in files, in memory, to find their copies.

mod conversations;
pub mod engine;
mod files;
mod formed;
pub mod forms;
mod keys;
mod known;
pub mod named;
mod parse;
mod plan;
mod reach;
mod rules;
mod sources;
#[cfg(test)]
mod tests;
mod values;

pub use conversations::{Cache, Conversations, Leak, Removed, Spot, StillIn, conversations, remove as remove_from_conversations};
pub use plan::{Plan, Step, plan};
pub use reach::{Group, Item, Reach, within_reach};
pub use sources::is_env_file;

use known::Known;
use serde::Serialize;
use sources::{ALL, Place, Source};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
};

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Token,
    Password,
    AccessKey,
    /// Ends by itself after some hours.
    SessionToken,
    /// A private key without a passphrase.
    PrivateKey,
    /// Named like a secret, without saying which sort.
    Secret,
}

impl Kind {
    fn words(self) -> &'static str {
        match self {
            Self::Token => "token",
            Self::Password => "password",
            Self::AccessKey => "access key",
            Self::SessionToken => "session token",
            Self::PrivateKey => "private key without a passphrase",
            Self::Secret => "secret",
        }
    }
    /// One step higher if other accounts can read the file.
    fn severity(self, others_can_read: bool) -> Severity {
        let lasting = matches!(self, Self::Token | Self::AccessKey | Self::PrivateKey);
        match (lasting, others_can_read) {
            (true, true) => Severity::Critical,
            (true, false) | (false, true) => Severity::High,
            (false, false) => Severity::Medium,
        }
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Medium,
    High,
    Critical,
}

#[derive(Serialize, Debug, Clone)]
pub struct Finding {
    /// The same for the same file and key on every run. Says nothing about the secret.
    pub id: String,
    pub source: &'static str,
    pub title: String,
    pub file: PathBuf,
    /// Counted from 1.
    pub line: usize,
    pub key: String,
    pub kind: Kind,
    /// The public start of a known sort of token, if it has one, and `…`.
    pub hint: String,
    pub severity: Severity,
    /// The permissions let other accounts read the file.
    pub others_can_read: bool,
    /// The file is in one of the project folders.
    pub in_project: bool,
    /// Told by the form of the secret alone, not by what its source reads.
    #[serde(skip)]
    by_form: bool,
}

#[derive(Serialize, Debug)]
pub struct Unread {
    pub file: PathBuf,
    pub why: String,
}

#[derive(Serialize, Debug, Default)]
pub struct Report {
    /// The most severe first.
    pub findings: Vec<Finding>,
    pub unread: Vec<Unread>,
}

/// Every reader of files on one text, for the fuzzer.
#[doc(hidden)]
pub fn read_any(text: &str) {
    for source in ALL {
        let mut hits = source.find(text).unwrap_or_default();
        hits.extend(formed::hits(text, &hits));
        source.includes(Path::new("/home"), text);
    }
    conversations::read_any(text);
}

/// Files that others load, per place that names them.
const MOST_INCLUDED: usize = 64;

/// Looks through the known places below `home` and in the `projects` folders.
pub fn scan(home: &Path, projects: &[PathBuf]) -> Report {
    look_through(home, projects, &mut Vec::new())
}

/// The secrets of those places, values and all.
fn known(home: &Path, projects: &[PathBuf]) -> Vec<Known> {
    let mut known = Vec::new();
    look_through(home, projects, &mut known);
    known
}

fn look_through(home: &Path, projects: &[PathBuf], known: &mut Vec<Known>) -> Report {
    let mut report = Report::default();
    let in_projects = |name: &str| ALL.iter().flat_map(|s| s.places()).any(|p| matches!(p, Place::InProjects(wanted) if wanted(name)));
    let walked = files::walk(projects, in_projects, &mut report.unread);
    // Each file is read once, by the first source that names it.
    let mut read = HashSet::new();
    for &source in ALL {
        let mut open = VecDeque::new();
        for place in source.places() {
            match place {
                Place::File(path) => open.push_back((home.join(path), false)),
                Place::FilesIn(folder) => {
                    open.extend(files::in_folder(&home.join(folder), &mut report.unread).into_iter().map(|f| (f, false)));
                }
                Place::InProjects(wanted) => {
                    let named = walked.files.iter().filter(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(wanted));
                    open.extend(named.map(|f| (f.clone(), true)));
                }
                Place::InRepositories(path) => open.extend(walked.repositories.iter().map(|r| (r.join(path), true))),
            }
        }
        let mut included = 0;
        while let Some((file, in_project)) = open.pop_front() {
            if !read.insert(file.clone()) {
                continue;
            }
            for next in look(source, home, file, in_project, &mut report, known) {
                if included < MOST_INCLUDED {
                    included += 1;
                    open.push_back((next, in_project));
                }
            }
        }
    }
    report.findings.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.file.cmp(&b.file)).then(a.line.cmp(&b.line)));
    report
}

/// What a file holds, and the files that it loads.
fn look(source: &dyn Source, home: &Path, file: PathBuf, in_project: bool, report: &mut Report, known: &mut Vec<Known>) -> Vec<PathBuf> {
    let read = match files::read(&file, source.limit()) {
        Ok(None) => return Vec::new(),
        Ok(Some(read)) => read,
        Err(why) => {
            report.unread.push(Unread { file, why });
            return Vec::new();
        }
    };
    let mut hits = match source.find(&read.text) {
        Ok(hits) => hits,
        Err(why) => {
            report.unread.push(Unread { file, why: why.into() });
            return Vec::new();
        }
    };
    hits.extend(formed::hits(&read.text, &hits));
    let mut seen = HashMap::<String, usize>::new();
    for hit in hits {
        let nth = seen.entry(hit.key.clone()).or_default();
        *nth += 1;
        report.findings.push(Finding {
            id: id(source.id(), &file, &hit.key, *nth),
            source: source.id(),
            title: format!("{} {}", source.title(), hit.kind.words()),
            file: file.clone(),
            line: hit.line,
            severity: hit.kind.severity(read.others_can_read),
            key: hit.key,
            kind: hit.kind,
            hint: hit.hint,
            others_can_read: read.others_can_read,
            in_project,
            by_form: hit.by_form,
        });
        if let (Some(value), Some(finding)) = (hit.secret, report.findings.last()) {
            known.push(Known::new(finding, value));
        }
    }
    source.includes(home, &read.text)
}

impl Finding {
    /// The folder of the file, if that is one of a project.
    fn project(&self) -> &str {
        let folder = self.file.parent().filter(|_| self.in_project).and_then(Path::file_name);
        folder.and_then(|n| n.to_str()).unwrap_or_default()
    }
}

/// FNV-1a, which unlike the standard hasher gives the same answer in every build.
fn id(source: &str, file: &Path, key: &str, nth: usize) -> String {
    let parts = [file.as_os_str().as_encoded_bytes(), key.as_bytes(), &nth.to_le_bytes()];
    let hash = parts
        .iter()
        .flat_map(|p| p.iter().chain(&[0]))
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{source}-{hash:016x}")
}

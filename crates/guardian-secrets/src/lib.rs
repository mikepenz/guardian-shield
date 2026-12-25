//! Secrets lying in plain text in a home folder, and how to move them into a password manager.
//! Only reads files, never changes one or runs a program.
//!
//! Every kind of place has a file of its own in `sources`. To add one, write that file and name it in `ALL`.
//! A secret never leaves the function that found it: what is kept of it is a masked hint.

mod files;
pub mod forms;
mod parse;
mod plan;
mod sources;
#[cfg(test)]
mod tests;
mod values;

pub use plan::{Plan, Step, plan};
pub use sources::is_env_file;

use serde::Serialize;
use sources::{ALL, Place, Source};
use std::{collections::HashMap, path::{Path, PathBuf}};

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

/// Looks through the known places below `home` and the `.env` files in the `projects` folders.
pub fn scan(home: &Path, projects: &[PathBuf]) -> Report {
    let mut report = Report::default();
    let in_projects = |name: &str| ALL.iter().flat_map(|s| s.places()).any(|p| matches!(p, Place::InProjects(wanted) if wanted(name)));
    let walked = files::walk(projects, in_projects, &mut report.unread);
    for &source in ALL {
        for place in source.places() {
            let found = match place {
                Place::File(path) => vec![home.join(path)],
                Place::FilesIn(folder) => files::in_folder(&home.join(folder), &mut report.unread),
                Place::InProjects(wanted) => walked.iter().filter(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(wanted)).cloned().collect(),
            };
            for file in found {
                look(source, file, &mut report);
            }
        }
    }
    report.findings.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.file.cmp(&b.file)).then(a.line.cmp(&b.line)));
    report
}

fn look(source: &dyn Source, file: PathBuf, report: &mut Report) {
    let hits = match files::read(&file) {
        Ok(None) => return,
        Ok(Some(read)) => source.find(&read.text).map(|hits| (hits, read.others_can_read)).map_err(String::from),
        Err(why) => Err(why),
    };
    let (hits, others_can_read) = match hits {
        Ok(hits) => hits,
        Err(why) => return report.unread.push(Unread { file, why }),
    };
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
            severity: hit.kind.severity(others_can_read),
            key: hit.key,
            kind: hit.kind,
            hint: hit.hint,
            others_can_read,
        });
    }
}

/// The secrets in the usual settings files below `home` and in the `.env` files at the top of one project, to recognise
/// them when they turn up elsewhere. They are only kept in memory: whoever calls this must never print or store one.
/// What is short or an ordinary word is left out, since it would turn up by chance.
pub fn known(home: &Path, project: &Path) -> Vec<String> {
    let mut all = Vec::new();
    let in_project: Vec<PathBuf> = files::in_folder(project, &mut Vec::new());
    for &source in ALL {
        for place in source.places() {
            let found = match place {
                Place::File(path) => vec![home.join(path)],
                // Only private keys lie there, which are told by their form.
                Place::FilesIn(_) => Vec::new(),
                Place::InProjects(wanted) => in_project.iter().filter(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(wanted)).cloned().collect(),
            };
            for file in found {
                let Ok(Some(read)) = files::read(&file) else { continue };
                all.extend(source.find(&read.text).unwrap_or_default().into_iter().map(|h| h.secret).filter(|s| values::is_telling(s)));
            }
        }
    }
    all.sort();
    all.dedup();
    all
}

/// FNV-1a, which unlike the standard hasher gives the same answer in every build.
fn id(source: &str, file: &Path, key: &str, nth: usize) -> String {
    let parts = [file.as_os_str().as_encoded_bytes(), key.as_bytes(), &nth.to_le_bytes()];
    let hash = parts.iter().flat_map(|p| p.iter().chain(&[0])).fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{source}-{hash:016x}")
}

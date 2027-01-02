//! What code that ran on this Mac could have reached, and in which order to replace it: the secrets that the scan finds
//! in files, and the sign-ins that keep theirs elsewhere. Of the latter only whether a file or folder is there is looked
//! at. Nothing is opened, no value is read and no keychain is asked.
//!
//! The places are grouped by what they open, one file each. A source of the scan says its own rank.

mod cloud;
mod code;
mod everything;
mod registries;
mod servers;
mod services;
#[cfg(test)]
mod tests;

use crate::{Finding, Unread, scan, sources::ALL};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What to replace first, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// Gives access to everything else.
    Access,
    /// Can publish in your name, which spreads the malware.
    Publish,
    Code,
    Cloud,
    Servers,
    /// Costs money when someone else uses it.
    Paid,
    Rest,
}

const RANKS: &[(Rank, &str)] = &[
    (Rank::Access, "What gives access to everything else. Do this from another device"),
    (Rank::Publish, "Registry tokens, as they can spread the malware in your name"),
    (Rank::Code, "Code hosting"),
    (Rank::Cloud, "Clouds and clusters"),
    (Rank::Servers, "Server keys and databases"),
    (Rank::Paid, "Paid services"),
    (Rank::Rest, "Everything else"),
];

/// A sign-in that may be on this Mac.
pub(crate) struct Entry {
    pub id: &'static str,
    pub rank: Rank,
    pub title: &'static str,
    /// Below the home folder. One of them being there is enough.
    pub home: &'static [&'static str],
    /// Below `/`.
    pub system: &'static [&'static str],
    /// Listed on every Mac, as every Mac has it or nothing tells.
    pub always: bool,
    pub replace: &'static str,
    /// Where to look for what was done with it.
    pub misuse: &'static str,
}

impl Entry {
    pub(crate) const fn new(id: &'static str, rank: Rank, title: &'static str, replace: &'static str, misuse: &'static str) -> Self {
        Self { id, rank, title, home: &[], system: &[], always: false, replace, misuse }
    }
    pub(crate) const fn at(mut self, home: &'static [&'static str]) -> Self {
        self.home = home;
        self
    }
    pub(crate) const fn or_app(mut self, system: &'static [&'static str]) -> Self {
        self.system = system;
        self
    }
    pub(crate) const fn always(mut self) -> Self {
        self.always = true;
        self
    }

    /// The first of its places that is there.
    fn there(&self, home: &Path, system: &Path) -> Option<PathBuf> {
        let all = self.home.iter().map(|p| home.join(p)).chain(self.system.iter().map(|p| system.join(p)));
        all.into_iter().find(|p| p.symlink_metadata().is_ok())
    }
}

fn entries() -> impl Iterator<Item = &'static Entry> {
    [everything::ALL, registries::ALL, code::ALL, cloud::ALL, servers::ALL, services::ALL].into_iter().flatten()
}

/// One thing to replace.
#[derive(Serialize, Debug, Clone)]
pub struct Item {
    /// The same on every run, for a list of what is done. Says nothing about a secret.
    pub id: String,
    pub rank: u8,
    pub title: String,
    /// The file or folder, if one told.
    pub place: Option<PathBuf>,
    /// The line, for a secret that lies there in plain text.
    pub line: Option<usize>,
    pub replace: String,
    pub misuse: &'static str,
}

#[derive(Serialize, Debug)]
pub struct Group {
    pub rank: u8,
    pub title: &'static str,
}

/// For the app only: it says where to look, so neither the service nor agents get it.
#[derive(Serialize, Debug)]
pub struct Reach {
    pub groups: Vec<Group>,
    /// By rank, and within one the secrets in plain text first.
    pub items: Vec<Item>,
    pub unread: Vec<Unread>,
}

/// `system` stands for `/`.
pub fn within_reach(home: &Path, system: &Path, projects: &[PathBuf]) -> Reach {
    let report = scan(home, projects);
    let found = report.findings.iter().map(in_a_file);
    let signed_in = entries().filter_map(|e| {
        let place = e.there(home, system);
        (e.always || place.is_some()).then(|| Item {
            id: format!("reach:{}", e.id),
            rank: e.rank as u8 + 1,
            title: e.title.into(),
            // For what every Mac has, the path says nothing.
            place: place.filter(|_| !e.always),
            line: None,
            replace: e.replace.into(),
            misuse: e.misuse,
        })
    });
    let mut items: Vec<Item> = found.chain(signed_in).collect();
    items.sort_by_key(|i| (i.rank, i.line.is_none()));
    let groups = RANKS.iter().map(|&(rank, title)| Group { rank: rank as u8 + 1, title });
    Reach { groups: groups.filter(|g| items.iter().any(|i| i.rank == g.rank)).collect(), items, unread: report.unread }
}

fn in_a_file(finding: &Finding) -> Item {
    let source = ALL.iter().find(|s| s.id() == finding.source);
    // A token whose public start tells what it opens goes by that, wherever it lies.
    let rank = of_token(&finding.hint).or_else(|| source.map(|s| s.rank())).unwrap_or(Rank::Rest);
    let replace = source.map_or_else(|| "Replace it where it was made.".into(), |s| s.rotate(finding).text);
    Item {
        id: finding.id.clone(),
        rank: rank as u8 + 1,
        title: format!("{}: {}", finding.title, finding.key),
        place: Some(finding.file.clone()),
        line: Some(finding.line),
        replace,
        misuse: "Where this secret gives access: sign-ins, changes and usage that you don’t know.",
    }
}

fn of_token(hint: &str) -> Option<Rank> {
    let starts = |all: &[&str]| all.iter().any(|p| hint.starts_with(p));
    match hint {
        _ if starts(&["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-"]) => Some(Rank::Code),
        _ if starts(&["npm_", "pypi-"]) => Some(Rank::Publish),
        _ if starts(&["AKIA", "ASIA"]) => Some(Rank::Cloud),
        _ if starts(&["sk-", "sk_live_", "rk_live_"]) => Some(Rank::Paid),
        _ => None,
    }
}

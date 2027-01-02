//! What is a hit, how much it says, and what was not looked at. The counts and that list come from the run.

use crate::{Collected, Trace, copies, persistence, shown, text};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// A version by name, as the service compares it with its advisories.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pin {
    pub ecosystem: String,
    pub package: String,
    pub version: String,
}

/// A version that the advisories list as malware.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Malware {
    #[serde(flatten)]
    pub pin: Pin,
    pub advisory: String,
}

/// What the service says about the pins.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub malware: Vec<Malware>,
    /// How many versions and ranges of npm and PyPI are listed as malware.
    pub records: Option<u64>,
    /// When the advisories were last fetched. Unix seconds.
    pub data_from: Option<i64>,
    /// What to know before revoking a token, set while something of what was asked about is malware.
    pub revoke_warning: Option<String>,
}

/// Malware that the history of the service says was downloaded or locked here.
#[derive(Debug, Clone)]
pub struct Known {
    pub malware: Malware,
    pub projects: Vec<String>,
}

/// How much a hit says, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// A lockfile or the history names it, and no copy was found. It may have run then.
    Listed,
    /// A copy in a download cache only. It may have run elsewhere.
    Cached,
    /// In a project or an environment. Treat it as run.
    Installed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub path: String,
    pub cached: bool,
    /// Files that stay behind when the folder is removed.
    pub also: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    #[serde(flatten)]
    pub pin: Pin,
    pub advisory: String,
    pub level: Level,
    pub copies: Vec<Place>,
    /// Projects whose lockfile or history names it.
    pub listed_in: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Checked {
    /// The folders with projects that were searched.
    pub folders: Vec<String>,
    /// Projects with a lockfile.
    pub projects: usize,
    pub installed: usize,
    pub cached: usize,
    /// How many known startup items, files and command lines were looked for.
    pub known_traces: usize,
    pub records: Option<u64>,
    pub data_from: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Unix seconds.
    pub at: i64,
    /// Whether the service compared what was found. Without that, no copy can be told to be malware.
    pub matched: bool,
    /// The most telling first.
    pub hits: Vec<Hit>,
    /// What malware may have left behind, the sure ones first. Found without the service.
    pub traces: Vec<Trace>,
    pub checked: Checked,
    pub not_checked: Vec<String>,
}

impl Collected {
    /// Every version that was found, each once, to ask the service about.
    pub fn pins(&self) -> Vec<Pin> {
        let copies = self.copies.values().map(|c| (c.ecosystem, &c.package, &c.version));
        let locked = self.locked.iter().map(|i| (i.ecosystem, &i.package, &i.version));
        let all: BTreeSet<_> = copies.chain(locked).collect();
        all.into_iter().map(|(e, p, v)| Pin { ecosystem: e.into(), package: p.clone(), version: v.clone() }).collect()
    }

    /// What of it is a hit. `answer` is nothing if the service could not be asked.
    pub fn judge(&self, answer: Option<&Answer>, known: &[Known], at: i64) -> Report {
        struct Found {
            advisory: String,
            copies: BTreeMap<String, Place>,
            listed_in: BTreeSet<String>,
        }
        let mut found: BTreeMap<Pin, Found> = BTreeMap::new();
        let mut hit = |m: &Malware| -> Pin {
            found.entry(m.pin.clone()).or_insert_with(|| Found {
                advisory: m.advisory.clone(),
                copies: BTreeMap::new(),
                listed_in: BTreeSet::new(),
            });
            m.pin.clone()
        };
        let mut listed: Vec<(Pin, String)> = Vec::new();
        for k in known {
            let pin = hit(&k.malware);
            listed.extend(k.projects.iter().filter(|p| !p.is_empty()).map(|p| (pin.clone(), shown(p))));
        }
        let bad: BTreeMap<&Pin, &Malware> = answer.into_iter().flat_map(|a| &a.malware).map(|m| (&m.pin, m)).collect();
        bad.values().for_each(|m| drop(hit(m)));
        for item in &self.locked {
            let pin = Pin { ecosystem: item.ecosystem.into(), package: item.package.clone(), version: item.version.clone() };
            if !item.project.is_empty() {
                listed.push((pin, shown(&item.project)));
            }
        }
        for (pin, project) in listed {
            if let Some(f) = found.get_mut(&pin) {
                f.listed_in.insert(project);
            }
        }
        let (mut installed, mut cached) = (0, 0);
        let mut counted: Option<&Path> = None;
        for ((path, _), copy) in &self.copies {
            // One path can be read for more than one name.
            if counted != Some(path) {
                counted = Some(path);
                if copy.cached { cached += 1 } else { installed += 1 }
            }
            let pin = Pin { ecosystem: copy.ecosystem.into(), package: copy.package.clone(), version: copy.version.clone() };
            if let Some(f) = found.get_mut(&pin) {
                let also = copies::ALL.iter().filter(|c| c.ecosystem() == copy.ecosystem).flat_map(|c| c.files(path));
                let place = Place { path: text(path), cached: copy.cached, also: also.map(|f| text(&f)).collect() };
                f.copies.insert(place.path.clone(), place);
            }
        }
        let mut hits: Vec<Hit> = found
            .into_iter()
            .map(|(pin, f)| {
                let level = match f.copies.values().map(|c| c.cached).min() {
                    Some(false) => Level::Installed,
                    Some(true) => Level::Cached,
                    None => Level::Listed,
                };
                let copies = f.copies.into_values().collect();
                Hit { pin, advisory: f.advisory, level, copies, listed_in: f.listed_in.into_iter().collect() }
            })
            .collect();
        hits.sort_by(|a, b| b.level.cmp(&a.level).then_with(|| a.pin.cmp(&b.pin)));
        let projects: BTreeSet<&str> = self.locked.iter().map(|i| i.project.as_str()).filter(|p| !p.is_empty()).collect();
        let checked = Checked {
            folders: self.folders.iter().map(|f| text(f)).collect(),
            projects: projects.len(),
            installed,
            cached,
            known_traces: persistence::count(),
            records: answer.and_then(|a| a.records),
            data_from: answer.and_then(|a| a.data_from),
        };
        Report { at, matched: answer.is_some(), hits, traces: self.traces.clone(), checked, not_checked: self.not_checked() }
    }

    fn not_checked(&self) -> Vec<String> {
        let some = |all: &BTreeSet<std::path::PathBuf>| {
            let named: Vec<_> = all.iter().take(3).map(|f| text(f)).collect();
            let more = all.len() - named.len();
            format!("{}{}", named.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() })
        };
        let mut all = Vec::new();
        if !self.unreadable.is_empty() {
            all.push(format!("folders that could not be read: {}", some(&self.unreadable)));
        }
        if !self.unsearched.is_empty() {
            all.push(format!("caches that cannot be searched by name: {}", some(&self.unsearched)));
        }
        all.extend(
            [
                "copies of packages of other ecosystems than npm and PyPI, and caches that a setting moved elsewhere",
                "hooks and tasks in the settings of coding agents and editors, and traces that are not in our list",
                "unknown or new malware, and what only ran in memory",
                "files and processes that only an administrator can see, and other accounts",
                "containers, virtual machines and CI",
                "whether data was already sent",
            ]
            .map(str::to_owned),
        );
        all
    }
}

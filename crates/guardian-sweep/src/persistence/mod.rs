//! What malware leaves behind to come back, or to keep going: files, startup items and running programs that
//! `indicators.toml` names. Data never acts: a match only says that something is there.
//!
//! Entries in the settings of coding agents and editors that run such files, such as a hook or a task, are not matched
//! here. The readers of those settings are to do that.

mod data;
mod processes;

pub use processes::{Process, running};

use crate::{Places, text};
use data::{At, Indicator, Match, What};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, atomic::AtomicBool},
};

const SHIPPED: &str = include_str!("../../indicators.toml");
/// Larger files are not read: what is looked for is a few kilobytes, or a program of a few megabytes.
const LARGEST: u64 = 64 << 20;
const LARGEST_PLIST: u64 = 1 << 20;
/// Where startup items lie.
const LAUNCH: &[&str] = &["Library/LaunchAgents", "Library/LaunchDaemons"];

/// The tests make sure that the shipped file reads.
static ALL: LazyLock<Vec<Indicator>> = LazyLock::new(|| data::parse(SHIPPED).unwrap_or_default());

/// What `launchctl` needs to know about a startup item.
#[derive(Debug, Clone, Serialize)]
pub struct Startup {
    pub label: String,
    /// Runs for the whole Mac.
    pub daemon: bool,
    /// The file belongs to an administrator.
    pub admin: bool,
}

/// Something on this Mac that an indicator names.
#[derive(Debug, Clone, Serialize)]
pub struct Trace {
    pub id: &'static str,
    /// The malware it is a trace of.
    pub name: &'static str,
    pub seen: &'static str,
    /// `file`, `folder`, `startup item` or `running process`.
    pub what: &'static str,
    /// The path, or the number of the process.
    pub place: String,
    /// A label, a checksum or the content says so. Otherwise only the name does, which can be a legitimate one.
    pub sure: bool,
    /// It lies in a project, so it can have come with the repository without ever having run here.
    pub in_project: bool,
    /// Set if it is a startup item.
    pub startup: Option<Startup>,
    pub token_watcher: bool,
    pub remote_access: bool,
    pub steals: &'static str,
    pub sources: &'static [String],
}

/// Folder names below which the walk has to note the project, such as `.claude`.
pub(crate) fn project_marks() -> BTreeSet<&'static str> {
    let paths = ALL.iter().flat_map(|i| &i.matches).filter_map(|m| match &m.what {
        What::File(At::Project(p)) | What::Folder(At::Project(p)) => Some(p.as_str()),
        _ => None,
    });
    paths.filter_map(|p| p.split_once('/').map(|(first, _)| first)).collect()
}

/// How many things are looked for.
pub(crate) fn count() -> usize {
    ALL.iter().map(|i| i.matches.len()).sum()
}

/// Where the walk found what matters: project folders and `site-packages`.
pub(crate) struct Where<'a> {
    pub projects: &'a BTreeSet<PathBuf>,
    pub sites: &'a BTreeSet<PathBuf>,
}

pub(crate) fn traces(places: &Places, found: &Where, unreadable: &mut BTreeSet<PathBuf>, stop: &AtomicBool) -> Vec<Trace> {
    traces_of(&ALL, places, found, unreadable, stop)
}

fn traces_of(
    indicators: &'static [Indicator],
    places: &Places,
    found: &Where,
    unreadable: &mut BTreeSet<PathBuf>,
    stop: &AtomicBool,
) -> Vec<Trace> {
    let startup = startup_items(places, unreadable);
    let mut all: BTreeMap<(&str, &str, String), Trace> = BTreeMap::new();
    for indicator in indicators {
        let mut add = |what: &'static str, place: String, sure: bool, in_project: bool| {
            let trace = Trace {
                id: &indicator.id,
                name: &indicator.name,
                seen: &indicator.seen,
                what,
                place: place.clone(),
                sure,
                in_project,
                startup: None,
                token_watcher: indicator.token_watcher,
                remote_access: indicator.remote_access,
                steals: &indicator.steals,
                sources: &indicator.sources,
            };
            // A startup item can be named by its label and by its path, and is told once.
            let there = all.entry((&indicator.id, what, place)).or_insert_with(|| trace.clone());
            there.sure |= sure;
        };
        for m in &indicator.matches {
            match &m.what {
                What::Nothing => {}
                What::File(at) => {
                    for path in resolve(places, found, at) {
                        if let Some(sure) = file(&path, m, stop) {
                            add("file", text(&path), sure, matches!(at, At::Project(_)));
                        }
                    }
                }
                What::Folder(at) => {
                    let there = resolve(places, found, at).into_iter().filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()));
                    there.for_each(|p| add("folder", text(&p), false, matches!(at, At::Project(_))));
                }
                What::Label(label) => {
                    let named = startup.iter().filter(|(_, body)| labelled(body, label));
                    named.for_each(|(path, _)| add("file", text(path), true, false));
                }
                What::Process(words) => {
                    let running = places.processes.iter().filter(|p| words.iter().all(|w| p.command.contains(w)));
                    running.for_each(|p| add("running process", p.pid.to_string(), false, false));
                }
            }
        }
    }
    let mut all: Vec<Trace> = all.into_values().collect();
    for trace in all.iter_mut().filter(|t| t.what == "file") {
        trace.startup = startup_of(places, indicators, &startup, Path::new(&trace.place));
    }
    all.sort_by(|a, b| b.sure.cmp(&a.sure).then_with(|| (a.id, &a.place).cmp(&(b.id, &b.place))));
    all
}

fn resolve(places: &Places, found: &Where, at: &At) -> Vec<PathBuf> {
    match at {
        At::Home(below) => vec![places.home.join(below)],
        At::System(below) => vec![places.system.join(below)],
        At::Project(below) => found.projects.iter().chain([&places.home]).map(|p| p.join(below)).collect(),
        At::Site(below) => found.sites.iter().map(|s| s.join(below)).collect(),
    }
}

/// The startup item that the file at this place is. Its label is the one the indicator names, or else its file's name,
/// as is usual.
fn startup_of(places: &Places, indicators: &[Indicator], startup: &[(PathBuf, Vec<u8>)], path: &Path) -> Option<Startup> {
    let (_, body) = startup.iter().find(|(p, _)| p == path)?;
    let named = indicators.iter().flat_map(|i| &i.matches).find_map(|m| match &m.what {
        What::Label(label) if labelled(body, label) => Some(label.clone()),
        _ => None,
    });
    let label = named.or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
    let admin = !path.starts_with(&places.home);
    Some(Startup { label, daemon: admin && path.parent().is_some_and(|p| p.ends_with("LaunchDaemons")), admin })
}

/// Whether the file is there, and if so whether its content says more than its name.
fn file(path: &Path, m: &Match, stop: &AtomicBool) -> Option<bool> {
    let meta = fs::symlink_metadata(path).ok().filter(|m| !m.is_dir())?;
    let readable = meta.is_file() && meta.len() <= LARGEST;
    let hashed = || m.sha256.as_ref().is_some_and(|wanted| guardian_import::checksum(path, stop).is_ok_and(|is| is == *wanted));
    let held = || {
        !m.contains.is_empty()
            && guardian_import::read(path, LARGEST_PLIST)
                .is_some_and(|(body, _)| m.contains.iter().all(|c| body.windows(c.len()).any(|w| w == c.as_bytes())))
    };
    let sure = readable && (hashed() || held());
    (sure || !m.only_if_content).then_some(sure)
}

fn startup_items(places: &Places, unreadable: &mut BTreeSet<PathBuf>) -> Vec<(PathBuf, Vec<u8>)> {
    let folders = LAUNCH.iter().map(|f| places.system.join(f)).chain([places.home.join(LAUNCH[0])]);
    let mut all = Vec::new();
    for folder in folders {
        match fs::read_dir(&folder) {
            Ok(entries) => {
                for path in entries.flatten().map(|e| e.path()) {
                    match guardian_import::read(&path, LARGEST_PLIST) {
                        Some((body, _)) => all.push((path, body)),
                        None => drop(unreadable.insert(path)),
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => drop(unreadable.insert(folder)),
        }
    }
    all
}

/// Whether a property list names this label. As text, the label follows its key. The binary form keeps names apart
/// from values, so there a text that is exactly the label has to do.
fn labelled(body: &[u8], label: &str) -> bool {
    if body.starts_with(b"bplist") {
        // A text of ASCII is its length and then its bytes.
        let start = match u8::try_from(label.len()) {
            Ok(n @ ..15) => vec![0x50 | n],
            Ok(n) => vec![0x5f, 0x10, n],
            Err(_) => return false,
        };
        let whole = [start.as_slice(), label.as_bytes()].concat();
        return body.windows(whole.len()).any(|w| w == whole);
    }
    let text = String::from_utf8_lossy(body);
    text.split("<key>Label</key>").skip(1).any(|after| {
        let value = after.trim_start().strip_prefix("<string>").and_then(|v| v.split_once("</string>"));
        value.is_some_and(|(v, _)| v.trim() == label)
    })
}

/// For the fuzzer.
pub(crate) fn read_any(body: &[u8]) {
    labelled(body, "com.example.label");
    processes::parse(body);
    let _ = data::parse(&String::from_utf8_lossy(body));
}

#[cfg(test)]
mod tests;

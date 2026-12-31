//! Secrets that ended up in conversations with AI agents: what an agent read, ran or was told stays on disk. Looking
//! only reads files. Only [`remove`] changes them.
//!
//! Every agent has a file of its own here, which only declares where it keeps its conversations and where their records
//! say what. To add one, write that file and name it in `AGENTS`. How a secret is told is the business of
//! [`crate::engine`].
//!
//! A secret is found by its form, and also by its value if it lies in one of the files that [`crate::scan`] reads, which
//! finds passwords that have no form. The values are held only while the look lasts, and none is part of what comes out.

mod claude;
mod codex;
mod copilot;
mod cursor;
mod format;
mod gemini;
mod opencode;
mod read;
mod remove;
#[cfg(test)]
mod tests;
mod zed;

pub use remove::{Removed, remove};

use crate::{Kind, Severity, Unread, files, id};
use format::{Database, Format, Packed, Plain};
use read::{Needles, Seen};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    hash::{BuildHasher as _, RandomState},
    io,
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::SystemTime,
};

const AGENTS: &[&Agent] =
    &[&claude::CLAUDE, &codex::CODEX, &copilot::COPILOT, &gemini::GEMINI, &cursor::CURSOR, &opencode::OPENCODE, &zed::ZED];

/// The places that are told for one secret. All of them are counted.
const MOST_SPOTS: usize = 20;
/// More do not make it faster, and the Mac is in use.
const MOST_THREADS: usize = 8;

/// What one agent keeps and how to tell where a line of it is from.
struct Agent {
    title: &'static str,
    /// Below the home folder.
    stores: &'static [Store],
    /// Where a record of JSON says its conversation, the folder it worked in and its time: pointers as in `/payload/cwd`,
    /// the first that is there counts. What a line does not say, the first line of its file may.
    session: &'static [&'static str],
    folder: &'static [&'static str],
    time: &'static [&'static str],
}

/// A file or a folder of conversations. Links in it are not followed.
struct Store {
    path: &'static str,
    /// The conversation of a file, by its path below the store. `None` leaves it to the records.
    conversation: fn(&Path) -> Option<String>,
    format: &'static dyn Format,
    /// Which files of a folder are conversations, by their path below the store. A folder may hold logins too.
    takes: fn(&Path) -> bool,
}

impl Store {
    /// Files of text. Those that end in `.zst` are compressed ones.
    const fn new(path: &'static str, conversation: fn(&Path) -> Option<String>) -> Self {
        Self { path, conversation, format: &Plain, takes: |_| true }
    }
    const fn records(path: &'static str) -> Self {
        Self::new(path, |_| None)
    }
    const fn database(mut self, database: &'static Database) -> Self {
        self.format = database;
        self
    }
    const fn only(mut self, takes: fn(&Path) -> bool) -> Self {
        self.takes = takes;
        self
    }
}

/// For stores with a folder or a file for each conversation.
fn first_part(below: &Path) -> Option<String> {
    let name = below.components().next()?.as_os_str().to_str()?;
    Some(name.to_owned())
}

/// For stores with a file for each conversation.
fn file_name(below: &Path) -> Option<String> {
    Some(below.file_stem()?.to_str()?.to_owned())
}

impl Agent {
    /// Where a line is from. `below` is the path of its file below the store.
    fn origin(&self, store: &Store, below: &Path, head: &str, line: &str) -> Origin {
        let record = |text: &str| serde_json::from_str::<Value>(text).unwrap_or_default();
        let (line, head) = (record(line), record(head));
        let said = |record: &Value, pointers: &[&str]| pointers.iter().find_map(|p| record.pointer(p)?.as_str().map(str::to_owned));
        let either = |pointers| said(&line, pointers).or_else(|| said(&head, pointers));
        Origin {
            conversation: (store.conversation)(below).or_else(|| either(self.session)),
            folder: either(self.folder),
            day: said(&line, self.time).and_then(|t| t.get(..10).map(str::to_owned)),
        }
    }
}

#[derive(Default, Clone, Debug)]
struct Origin {
    conversation: Option<String>,
    /// Where the agent worked.
    folder: Option<String>,
    /// As `2026-01-31`.
    day: Option<String>,
}

/// One place of a secret in a conversation.
#[derive(Serialize, Debug, Clone)]
pub struct Spot {
    pub agent: &'static str,
    pub file: PathBuf,
    /// The first line of the file that holds it, counted from 1. 0 in a database, which has no lines.
    pub line: usize,
    pub folder: Option<String>,
    pub day: Option<String>,
}

/// A file that the secret still lies in.
#[derive(Serialize, Debug, Clone)]
pub struct StillIn {
    pub file: PathBuf,
    pub line: usize,
    pub key: String,
}

/// One secret, however often it was said.
#[derive(Serialize, Debug, Clone)]
pub struct Leak {
    /// Which secret it is, for as long as the process runs.
    #[serde(skip)]
    identity: u64,
    /// The same on every look. Says no more about the secret than the hint does.
    pub id: String,
    pub title: String,
    pub kind: Kind,
    /// The public start of a known sort of token and, for a long random one, its last four characters.
    pub hint: String,
    pub severity: Severity,
    pub conversations: usize,
    pub times: usize,
    /// The newest first, the most `MOST_SPOTS`.
    pub spots: Vec<Spot>,
    pub still_in: Option<StillIn>,
}

#[derive(Serialize, Debug, Default)]
pub struct Conversations {
    /// The most severe first, then the newest.
    pub leaks: Vec<Leak>,
    pub unread: Vec<Unread>,
    /// How many files the conversations take up, and how many of them had to be read again.
    pub files: usize,
    pub read: usize,
}

/// What an earlier look found in each file, so that only changed files are read again. Holds no secret, and lives as
/// long as its owner: nothing of it is written down.
#[derive(Default)]
pub struct Cache {
    /// Which values were looked for. With others, every file has to be read again.
    needles: u64,
    files: HashMap<PathBuf, (Stamp, Vec<Seen>)>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// Tells secrets apart without keeping them. The key is made anew in every process, so the number says nothing
/// elsewhere.
fn identity(secret: &str) -> u64 {
    static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    KEY.hash_one(secret)
}

/// A file to look at.
struct Job {
    agent: &'static Agent,
    store: &'static Store,
    file: PathBuf,
    format: &'static dyn Format,
    stamp: Stamp,
    others_can_read: bool,
}

/// Every file of a store, without following links.
fn list(agent: &'static Agent, store: &'static Store, root: &Path, path: PathBuf, jobs: &mut Vec<Job>, unread: &mut Vec<Unread>) {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => return unread.push(Unread { file: path, why: e.to_string() }),
    };
    if meta.is_dir() {
        for inside in files::in_folder(&path, unread) {
            list(agent, store, root, inside, jobs, unread);
        }
    // Pictures and documents hold no text to search.
    } else if meta.is_file() && !["png", "jpg", "jpeg", "gif", "webp", "pdf"].contains(&extension(&path)) {
        if !(store.takes)(path.strip_prefix(root).unwrap_or(&path)) {
            return;
        }
        let format: &'static dyn Format = if extension(&path) == "zst" { &Packed } else { store.format };
        let stamp = format.stamp(&path, &meta);
        jobs.push(Job { agent, store, file: path, format, stamp, others_can_read: meta.permissions().mode() & 0o077 != 0 });
    }
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default()
}

/// Runs `work` on every one of them, several at once. Each comes back with where it stood.
fn at_once<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<(usize, R)> {
    let next = AtomicUsize::new(0);
    let threads = thread::available_parallelism().map_or(1, usize::from).min(MOST_THREADS).min(all.len().max(1));
    let run = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(at) else { return done };
            done.push((at, work(one)));
        }
    };
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    })
}

/// Looks through the conversations of every known agent below `home`, also for the secrets that the files there and in
/// the `projects` folders hold.
pub fn conversations(home: &Path, projects: &[PathBuf], cache: &mut Cache) -> Conversations {
    look(home, projects, cache).0
}

/// What [`conversations`] tells, with the files that it went through and the values that it looked for.
fn look(home: &Path, projects: &[PathBuf], cache: &mut Cache) -> (Conversations, Vec<Job>, Needles) {
    let needles = Needles::new(crate::known(home, projects));
    if needles.fingerprint != cache.needles {
        *cache = Cache { needles: needles.fingerprint, files: HashMap::new() };
    }
    let mut out = Conversations::default();
    let mut jobs = Vec::new();
    for &agent in AGENTS {
        for store in agent.stores {
            let root = home.join(store.path);
            list(agent, store, &root, root.clone(), &mut jobs, &mut out.unread);
        }
    }
    // The largest first, so that no thread is left alone with one at the end.
    jobs.sort_by(|a, b| b.stamp.len.cmp(&a.stamp.len).then_with(|| a.file.cmp(&b.file)));
    let changed: Vec<&Job> = jobs.iter().filter(|j| cache.files.get(&j.file).is_none_or(|(stamp, _)| *stamp != j.stamp)).collect();
    out.files = jobs.len();
    out.read = changed.len();
    let seen = at_once(&changed, |job| {
        let below = job.file.strip_prefix(home.join(job.store.path)).unwrap_or(&job.file);
        read::file(&job.file, job.format, &needles, |head, line| job.agent.origin(job.store, below, head, line))
    });
    for (at, seen) in seen {
        let job = changed[at];
        match seen {
            Ok(seen) => {
                cache.files.insert(job.file.clone(), (job.stamp, seen));
            }
            // Gone since it was listed.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                cache.files.remove(&job.file);
            }
            Err(e) => {
                cache.files.remove(&job.file);
                out.unread.push(Unread { file: job.file.clone(), why: e.to_string() });
            }
        }
    }
    let there: HashSet<&Path> = jobs.iter().map(|j| j.file.as_path()).collect();
    cache.files.retain(|file, _| there.contains(file.as_path()));
    out.leaks = leaks(&jobs, cache, &needles);
    (out, jobs, needles)
}

/// What was seen in the files, put together by secret.
fn leaks(jobs: &[Job], cache: &Cache, needles: &Needles) -> Vec<Leak> {
    let mut by_secret: BTreeMap<u64, Vec<(&Job, &Seen)>> = BTreeMap::new();
    for job in jobs {
        for seen in cache.files.get(&job.file).into_iter().flat_map(|(_, seen)| seen) {
            by_secret.entry(seen.identity).or_default().push((job, seen));
        }
    }
    let mut leaks: Vec<Leak> = by_secret
        .into_iter()
        .map(|(identity, mut all)| {
            all.sort_by(|a, b| b.1.origin.day.cmp(&a.1.origin.day).then_with(|| a.0.file.cmp(&b.0.file)));
            let known = needles.known(identity);
            let (_, seen) = all[0];
            // By its form if it has one, else by what the file calls it.
            let form = all.iter().find(|(_, s)| !s.form.is_empty()).map(|(_, s)| *s);
            let kind = form.map_or_else(|| known.map_or(seen.kind, |k| k.kind), |s| s.kind);
            let hint = form.map_or(&seen.hint, |s| &s.hint).clone();
            let title = match (form, known) {
                (Some(s), _) => capital(s.form),
                (None, Some(k)) => k.title.clone(),
                (None, None) => capital(kind.words()),
            };
            // A hint with an end tells tokens apart and stays the same when old conversations are deleted.
            let id = match known {
                _ if hint.chars().last().is_some_and(|c| c != '…') => id("conversation", Path::new(&hint), &title, 0),
                Some(k) => id("conversation", Path::new(&k.id), "", 0),
                // Where it was said first, which stays when it is said again.
                None => all.last().map(|(j, s)| id("conversation", &j.file, &title, s.line)).unwrap_or_default(),
            };
            let conversations: HashSet<_> = all
                .iter()
                .map(|(j, s)| s.origin.conversation.as_deref().map_or_else(|| j.file.as_os_str().to_owned(), Into::into))
                .collect();
            Leak {
                identity,
                id,
                title,
                kind,
                severity: kind.severity(all.iter().any(|(j, _)| j.others_can_read)),
                hint,
                conversations: conversations.len(),
                times: all.iter().map(|(_, s)| s.times).sum(),
                spots: all
                    .iter()
                    .take(MOST_SPOTS)
                    .map(|(j, s)| Spot {
                        agent: j.agent.title,
                        file: j.file.clone(),
                        line: s.line,
                        folder: s.origin.folder.clone(),
                        day: s.origin.day.clone(),
                    })
                    .collect(),
                still_in: known.map(|k| StillIn { file: k.file.clone(), line: k.line, key: k.key.clone() }),
            }
        })
        .collect();
    // Secrets without a hint of their own, on one line, would share an id. The list needs each to be its own.
    let mut taken = HashMap::<String, usize>::new();
    for leak in &mut leaks {
        let nth = taken.entry(leak.id.clone()).or_default();
        *nth += 1;
        if *nth > 1 {
            leak.id = format!("{}-{nth}", leak.id);
        }
    }
    let newest = |l: &Leak| l.spots.first().and_then(|s| s.day.clone());
    leaks.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| newest(b).cmp(&newest(a))).then_with(|| a.id.cmp(&b.id)));
    leaks
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The reader of one block on one text, for the fuzzer.
pub(crate) fn read_any(text: &str) {
    let needles = Needles::new(Vec::new());
    let store = &claude::CLAUDE.stores[1];
    let mut origin = |head: &str, line: &str| claude::CLAUDE.origin(store, Path::new(""), head, line);
    read::block(text, Some(1), text.lines().next().unwrap_or_default(), &needles, &mut Vec::new(), &mut origin);
}

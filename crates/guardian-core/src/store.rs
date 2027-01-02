//! The local database. Reads are single indexed lookups; writes that happen on every download are batched by one thread.

mod approvals;
mod commits;
mod downloads;
mod exploited;
mod feed;
pub mod live;
mod malware;
mod news;
mod repositories;
mod stamps;

pub use commits::{PINNED, Passed, Stopped};
pub use downloads::{Compared, Download};
pub use news::{AlertRules, News};
pub use repositories::{Decision, Repository};
pub use stamps::{Moved, Sight, Stamped};

use crate::hold::Holds;
use crate::{
    Advisory, DAY, Policy, Reason, Verdict,
    advisory::{self, Parsed, Severity, problems},
    policy::{Approval, Date, Trust},
};
use guardian_registry::{ALL, Algorithm, Ecosystem, List, by_id};
use rusqlite::{Connection, OptionalExtension, Result, params};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, RwLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS setting(key TEXT PRIMARY KEY, value) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS state(key TEXT PRIMARY KEY, value TEXT) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS trust(eco TEXT, pattern TEXT, PRIMARY KEY(eco, pattern)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS rule(kind TEXT, eco TEXT, pattern TEXT, PRIMARY KEY(kind, eco, pattern)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS signer(eco TEXT, who TEXT, key TEXT, since INTEGER, PRIMARY KEY(eco, who, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS approval(id INTEGER PRIMARY KEY, eco TEXT, package TEXT, version TEXT, expires INTEGER);
CREATE TABLE IF NOT EXISTS advisory(eco TEXT, package TEXT, id TEXT, data TEXT, PRIMARY KEY(eco, package, id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS advisory_id ON advisory(id);
CREATE TABLE IF NOT EXISTS published(source TEXT, package TEXT, version TEXT, at INTEGER, PRIMARY KEY(source, package, version)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS checked(source TEXT, package TEXT, file TEXT, version TEXT, at INTEGER, exact INTEGER, algorithm INTEGER, digest BLOB,
  PRIMARY KEY(source, package, file)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS listing(id INTEGER PRIMARY KEY, key TEXT UNIQUE, etag TEXT, modified TEXT, gzip INTEGER, fresh_until INTEGER, used INTEGER, body BLOB);
CREATE TABLE IF NOT EXISTS used(eco TEXT, package TEXT, version TEXT, project TEXT, first INTEGER, last INTEGER, count INTEGER,
  PRIMARY KEY(eco, package, version, project)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS event(id INTEGER PRIMARY KEY, at INTEGER, eco TEXT, package TEXT, version TEXT, result TEXT, detail TEXT, project TEXT, tool TEXT, file TEXT NOT NULL DEFAULT '', bytes INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS event_at ON event(at);
CREATE INDEX IF NOT EXISTS event_eco ON event(eco);
CREATE INDEX IF NOT EXISTS event_stat ON event(at, result, eco, bytes);
CREATE INDEX IF NOT EXISTS event_files ON event(at, eco, package, version, file, bytes) WHERE bytes > 0 AND result IN ('ok','warn');
CREATE TABLE IF NOT EXISTS alert(eco TEXT, package TEXT, version TEXT, advisory TEXT, malware INTEGER, at INTEGER, done INTEGER DEFAULT 0,
  PRIMARY KEY(eco, package, version, advisory)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS held(eco TEXT, package TEXT, version TEXT, project TEXT, tool TEXT, first INTEGER, last INTEGER, published INTEGER,
  asked INTEGER, quiet INTEGER DEFAULT 0, note TEXT DEFAULT '', PRIMARY KEY(eco, package, version, project)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS folder(path TEXT PRIMARY KEY, name TEXT DEFAULT '', part_of TEXT DEFAULT '', kind TEXT DEFAULT '', archived INTEGER NOT NULL DEFAULT 0) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS irrelevant(project TEXT, eco TEXT, package TEXT, advisory TEXT, reason TEXT, at INTEGER, PRIMARY KEY(project, eco, package, advisory)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deleted(path TEXT PRIMARY KEY, since INTEGER) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY, at INTEGER, actor TEXT, action TEXT, detail TEXT, hash TEXT);
PRAGMA user_version = 1;";

/// Whether a version (?1, ?2, ?3) is used anywhere where a problem was not marked as not relevant, under any of the
/// names it goes by (?4, a JSON list). A mark on a project also holds for what belongs to it.
const CONCERNS: &str = "EXISTS(SELECT 1 FROM used u WHERE u.eco=?1 AND u.package=?2 AND u.version=?3 AND u.gone=0 AND (u.project!='' OR u.count>0)
  AND NOT EXISTS(SELECT 1 FROM irrelevant i WHERE i.eco=?1 AND i.package=?2 AND i.advisory IN (SELECT value FROM json_each(?4)) AND i.project IN (u.project, (SELECT part_of FROM folder WHERE path=u.project))))";

/// State: when the list of what waits was last cleared.
const CLEARED: &str = "cleared";

/// How much the cached listings may take on disk.
const LISTING_LIMIT: i64 = 256 << 20;

pub struct Store {
    path: PathBuf,
    read: Mutex<Connection>,
    /// For questions that can take a while, so that none of them makes a decision wait for the one connection above.
    reports: Reports,
    live: live::Live,
    write: Mutex<Connection>,
    log: Mutex<Option<mpsc::SyncSender<Job>>>,
    logger: Mutex<Option<thread::JoinHandle<()>>>,
    policy: RwLock<Arc<Policy>>,
    /// Goes up whenever earlier decisions may no longer hold.
    epoch: AtomicU64,
    changed: OnceLock<Box<dyn Fn() + Send + Sync>>,
    holds: Arc<Holds>,
}

enum Job {
    Event(Event),
    Published { source: String, package: String, dates: Vec<(String, i64)> },
    Signer([String; 3], i64),
    Checked { source: String, package: String, file: String, checked: Checked },
    Listing(String, Listing, i64),
    Fresh { key: String, until: i64, now: i64 },
    Flush(mpsc::SyncSender<()>),
}

/// What is known about a project folder besides its path.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Irrelevant {
    pub project: String,
    pub ecosystem: String,
    pub package: String,
    pub advisory: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Folder {
    pub path: String,
    /// The name a person gave it. Empty: the name of the folder.
    pub name: String,
    /// The folder of the project it belongs to, or empty.
    pub part_of: String,
    /// How that is known: `worktree`, `scratch`, or `chosen` by a person, which nothing else overrides.
    pub kind: String,
    /// A person is done with it, so its packages are left out unless asked for.
    pub archived: bool,
}

/// The folders that are archived, themselves or with the project they belong to, for use in a query.
pub const ARCHIVED: &str = "(SELECT path FROM folder WHERE archived != 0 OR part_of IN (SELECT path FROM folder WHERE archived != 0))";

/// One package download, allowed or not.
#[derive(Debug, Clone, Default)]
pub struct Event {
    pub at: i64,
    pub eco: &'static str,
    pub package: String,
    pub version: String,
    /// `ok`, `warn`, the id of the reason it was blocked, or [`HELD`].
    pub result: &'static str,
    pub detail: String,
    pub project: String,
    pub tool: String,
    /// Set when a version waits for its age.
    pub published: Option<i64>,
    /// Of a file that came through whole, so that the same one can be told from others of its version.
    pub file: String,
    /// How much of it came through.
    pub bytes: i64,
}

/// A newer version was left out of a listing. Nobody has asked for exactly this one.
/// Kinds of rules that are about packages by their name: what is never allowed, and what is fine without a signature.
pub const DENY: &str = "deny";
pub const UNSIGNED: &str = "unsigned";
pub const RULES_FOR: [&str; 2] = [DENY, UNSIGNED];
pub const HELD: &str = "held";
/// A download is kept open until a person decides. It shows as waiting, and counts as neither refused nor downloaded.
/// The detail is the id of the reason.
pub const ASKING: &str = "asking";

/// A version that waits, for one project.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Waiting {
    pub ecosystem: &'static str,
    pub package: String,
    pub version: String,
    pub project: String,
    pub tool: String,
    pub at: i64,
    pub published: Option<i64>,
    pub allowed_at: Option<i64>,
    /// This exact version was asked for and refused.
    pub asked: bool,
    /// The person chose to keep waiting.
    pub quiet: bool,
    /// Why an agent asks for it. Written by the agent.
    /// Empty if it waits for its age, else `unsigned` or `other-signer`.
    pub why: String,
    pub note: String,
    /// The version this project used last.
    pub used: Option<String>,
    /// Advisories for that version that this one is free of.
    pub fixes: Vec<String>,
    /// What "always trust" would cover.
    pub publisher: String,
    /// Until when a download of it is kept open for an answer.
    pub held_until: Option<i64>,
}

/// What was found out about one file. Published files never change, so this holds for good and saves asking again.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub version: String,
    pub date: Date,
    pub digest: Option<(Algorithm, Vec<u8>)>,
    /// Whether a signature was there and right. Also `false` if nobody looked.
    pub signed: bool,
}

/// A listing as the registry sent it.
#[derive(Debug, Clone)]
pub struct Listing {
    pub etag: Option<String>,
    pub modified: Option<String>,
    pub gzip: bool,
    pub fresh_until: i64,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub eco: String,
    pub package: String,
    pub version: String,
    pub advisory: String,
    pub malware: bool,
}

/// What a person was told about a version.
struct Told {
    advisory: String,
    malware: bool,
    at: i64,
    done: bool,
}

/// A known problem in something that was downloaded. Several records about the same one make one finding.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub ecosystem: &'static str,
    pub package: String,
    pub version: String,
    /// The record the problem is named by.
    pub advisory: String,
    /// Everything it goes by: the IDs of all records about it, their aliases and CVE numbers.
    pub ids: Vec<String>,
    pub malware: bool,
    /// Attackers use it right now.
    pub exploited: bool,
    pub severity: Severity,
    pub fixed_in: Option<String>,
    pub projects: Vec<String>,
    /// It lies in a cache, and no project is known to use it.
    pub only_cached: bool,
}

fn open(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    // Mapped pages belong to the file cache of macOS, which can drop them at any time, instead of to this process.
    // WAL lets reads go on during writes. After a power cut the last moments may be missing, the file stays intact.
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-1024; PRAGMA mmap_size=134217728; PRAGMA temp_store=MEMORY; PRAGMA journal_size_limit=16777216;")?;
    c.busy_timeout(Duration::from_secs(10))?;
    c.set_prepared_statement_cache_capacity(32);
    Ok(c)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How many questions for reports run at once.
const REPORTERS: usize = 3;

/// A few connections for questions of the windows. WAL lets them read at the same time as each other, and while
/// something is written.
struct Reports {
    all: Vec<Mutex<Connection>>,
    next: AtomicUsize,
}

impl Reports {
    fn open(path: &Path, n: usize) -> Result<Self> {
        Ok(Self { all: (0..n).map(|_| open(path).map(Mutex::new)).collect::<Result<_>>()?, next: AtomicUsize::new(0) })
    }
    /// One that is free, or the next in turn if all are busy.
    fn get(&self) -> MutexGuard<'_, Connection> {
        let first = self.next.fetch_add(1, Ordering::Relaxed);
        for i in 0..self.all.len() {
            match self.all[(first + i) % self.all.len()].try_lock() {
                Ok(c) => return c,
                Err(std::sync::TryLockError::Poisoned(e)) => return e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
        }
        lock(&self.all[first % self.all.len()])
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let write = open(path)?;
        write.execute_batch(SCHEMA)?;
        write.execute_batch(repositories::SCHEMA)?;
        write.execute_batch(exploited::SCHEMA)?;
        write.execute_batch(feed::SCHEMA)?;
        write.execute_batch(news::SCHEMA)?;
        write.execute_batch(commits::SCHEMA)?;
        write.execute_batch(downloads::SCHEMA)?;
        write.execute_batch(stamps::SCHEMA)?;
        // A project had the version once and its lockfile has another one now. Newer than the first databases.
        if write.prepare("SELECT gone FROM used").is_err() {
            write.execute_batch("ALTER TABLE used ADD COLUMN gone INTEGER NOT NULL DEFAULT 0")?;
        }
        if write.prepare("SELECT signed FROM checked").is_err() {
            write.execute_batch("ALTER TABLE checked ADD COLUMN signed INTEGER NOT NULL DEFAULT 0")?;
        }
        if write.prepare("SELECT archived FROM folder").is_err() {
            write.execute_batch("ALTER TABLE folder ADD COLUMN archived INTEGER NOT NULL DEFAULT 0")?;
        }
        if write.prepare("SELECT why FROM held").is_err() {
            write.execute_batch("ALTER TABLE held ADD COLUMN why TEXT NOT NULL DEFAULT ''")?;
        }
        if write.prepare("SELECT bytes FROM event").is_err() {
            write.execute_batch(
                "ALTER TABLE event ADD COLUMN file TEXT NOT NULL DEFAULT ''; ALTER TABLE event ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        approvals::migrate(&write)?;
        let policy = load_policy(&write)?;
        let mut own = open(path)?;
        let (tx, rx) = mpsc::sync_channel(4096);
        let logger = thread::Builder::new().name("store".into()).spawn(move || log(&mut own, &rx)).expect("start store thread");
        Ok(Self {
            path: path.to_owned(),
            read: Mutex::new(open(path)?),
            reports: Reports::open(path, REPORTERS)?,
            live: live::Live::default(),
            write: Mutex::new(write),
            log: Mutex::new(Some(tx)),
            logger: Mutex::new(Some(logger)),
            policy: RwLock::new(Arc::new(policy)),
            epoch: AtomicU64::new(1),
            changed: OnceLock::new(),
            holds: Arc::default(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The downloads that wait for a person right now. Kept in memory only, like the connections they wait on.
    pub fn holds(&self) -> &Arc<Holds> {
        &self.holds
    }

    /// Whether a person was asked about a version and has not answered.
    pub fn still_asks(&self, eco: &str, package: &str, version: &str) -> Result<bool> {
        const ASKS: &str = "SELECT EXISTS(SELECT 1 FROM held WHERE eco=?1 AND package=?2 AND version=?3 AND asked AND NOT quiet)";
        Ok(self.query(ASKS, [eco, package, version], |r| r.get(0))?.pop().unwrap_or(false))
    }

    /// Whether a person chose to keep waiting.
    pub fn kept_waiting(&self, eco: &str, package: &str, version: &str) -> Result<bool> {
        const QUIET: &str = "SELECT EXISTS(SELECT 1 FROM held WHERE eco=?1 AND package=?2 AND version=?3 AND quiet)";
        Ok(self.query(QUIET, [eco, package, version], |r| r.get(0))?.pop().unwrap_or(false))
    }
    pub fn policy(&self) -> Arc<Policy> {
        self.policy.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Changes what is allowed. The change and its line in the audit history are stored together or not at all.
    fn change<T>(&self, action: &str, detail: &str, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        // Before our own change covers it.
        notice_rules(&tx)?;
        let result = f(&tx)?;
        audit(&tx, action, detail)?;
        remember_rules(&tx)?;
        tx.commit()?;
        *self.policy.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(load_policy(&c)?);
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.tell();
        Ok(result)
    }
    /// A rule that is kept as text, such as a mirror.
    pub fn set_rule(&self, key: &str, value: &str, action: &str, detail: &str) -> Result<()> {
        debug_assert!(is_rule(key));
        self.change(action, detail, |c| c.execute("INSERT OR REPLACE INTO state VALUES(?,?)", [key, value]).map(drop))
    }
    /// Looks whether the rules or the history were changed by something else than this program. Every such change is
    /// told once. Someone who knows this check and is root can still hide it.
    pub fn check_rules(&self) -> Result<()> {
        let broken = self.history(i64::MAX)?.1.map(|id| id.to_string());
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let mut found = notice_rules(&tx)?;
        if broken.is_some() && broken != state(&tx, BROKEN)? {
            put(&tx, BROKEN, broken.as_deref().unwrap_or_default())?;
            changed_outside(&tx, "this history")?;
            found = true;
        }
        remember_rules(&tx)?;
        tx.commit()?;
        if found {
            *self.policy.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(load_policy(&c)?);
            self.epoch.fetch_add(1, Ordering::AcqRel);
            drop(c);
            self.tell();
        }
        Ok(())
    }
    /// When something else last changed the rules or the history.
    pub fn changed_outside(&self) -> Result<Option<i64>> {
        Ok(self.state(OUTSIDE)?.and_then(|t| t.parse().ok()))
    }
    /// Calls `f` after everything that a person could see change. It must return at once.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        let _ = self.changed.set(Box::new(f));
    }
    fn tell(&self) {
        if let Some(f) = self.changed.get() {
            f();
        }
    }
    pub fn set(&self, key: &str, value: i64) -> Result<()> {
        let old = self.setting(key)?.map_or("the default".to_owned(), |v| v.to_string());
        self.change("setting", &format!("{key} from {old} to {value}"), |c| {
            c.execute("INSERT OR REPLACE INTO setting VALUES(?,?)", params![key, value]).map(drop)
        })
    }
    /// Sets something for every ecosystem, also those that are added later. What was chosen for a single one is forgotten.
    pub fn set_for_all(&self, key: &str, value: i64) -> Result<()> {
        self.change("setting", &format!("{key} to {value} for all"), |c| {
            c.execute("DELETE FROM setting WHERE substr(key, 1, length(?1) + 1) = ?1 || ':'", [key])?;
            c.execute("INSERT OR REPLACE INTO setting VALUES(?,?)", params![key, value]).map(drop)
        })
    }
    pub fn setting(&self, key: &str) -> Result<Option<i64>> {
        lock(&self.read).prepare_cached("SELECT value FROM setting WHERE key=?")?.query_row([key], |r| r.get(0)).optional()
    }
    /// Adds a line to the history of what was changed and by whom.
    pub fn audit(&self, action: &str, detail: &str) -> Result<()> {
        audit(&lock(&self.write), action, detail)
    }
    /// The history since a moment, newest first, and the first line that does not fit to the one before, if any.
    pub fn history(&self, since: i64) -> Result<(Vec<Entry>, Option<i64>)> {
        let all = self.query("SELECT id, at, actor, action, detail, hash FROM audit ORDER BY id", [], |r| {
            Ok(Entry { id: r.get(0)?, at: r.get(1)?, actor: r.get(2)?, action: r.get(3)?, detail: r.get(4)?, hash: r.get(5)? })
        })?;
        let (mut before, mut broken) = (String::new(), None);
        for (i, e) in all.iter().enumerate() {
            if broken.is_none() && (e.id != i as i64 + 1 || e.hash != seal(&before, e.at, &e.actor, &e.action, &e.detail)) {
                broken = Some(e.id);
            }
            before.clone_from(&e.hash);
        }
        Ok((all.into_iter().rev().filter(|e| e.at > since).collect(), broken))
    }

    pub fn folders(&self) -> Result<Vec<Folder>> {
        self.query("SELECT path, name, part_of, kind, archived FROM folder ORDER BY path", [], |r| {
            Ok(Folder { path: r.get(0)?, name: r.get(1)?, part_of: r.get(2)?, kind: r.get(3)?, archived: r.get(4)? })
        })
    }
    /// The folders that a person is done with, and those that belong to them.
    pub fn archived(&self) -> Result<std::collections::HashSet<String>> {
        Ok(self.query(&format!("SELECT path FROM {ARCHIVED}"), [], |r| r.get(0))?.into_iter().collect())
    }
    pub fn archive(&self, path: &str, on: bool) -> Result<()> {
        lock(&self.write)
            .execute("INSERT INTO folder(path, archived) VALUES(?1,?2) ON CONFLICT DO UPDATE SET archived=?2", params![path, on])?;
        self.tell();
        Ok(())
    }
    /// Remembers what a folder belongs to, unless that is known already.
    pub fn link_folder(&self, path: &str, part_of: &str, kind: &str) -> Result<()> {
        let new = lock(&self.write).execute(
            "INSERT INTO folder(path, part_of, kind) VALUES(?1,?2,?3) ON CONFLICT DO UPDATE SET part_of=?2, kind=?3 WHERE kind = ''",
            [path, part_of, kind],
        )?;
        if new > 0 {
            self.tell();
        }
        Ok(())
    }
    pub fn is_linked(&self, path: &str) -> Result<bool> {
        lock(&self.read).prepare_cached("SELECT 1 FROM folder WHERE path=? AND kind != ''")?.exists([path])
    }
    /// A person names a folder. `part_of` is only given if they changed it.
    pub fn name_folder(&self, path: &str, name: &str, part_of: Option<&str>) -> Result<()> {
        let c = lock(&self.write);
        c.execute("INSERT INTO folder(path, name) VALUES(?1,?2) ON CONFLICT DO UPDATE SET name=?2", [path, name])?;
        if let Some(p) = part_of {
            c.execute("UPDATE folder SET part_of=?2, kind='chosen' WHERE path=?1", [path, p])?;
        }
        drop(c);
        self.tell();
        Ok(())
    }

    /// Bookkeeping that no decision depends on.
    pub fn state(&self, key: &str) -> Result<Option<String>> {
        lock(&self.read).prepare_cached("SELECT value FROM state WHERE key=?")?.query_row([key], |r| r.get(0)).optional()
    }
    pub fn set_state(&self, key: &str, value: &str) -> Result<()> {
        lock(&self.write).execute("INSERT OR REPLACE INTO state VALUES(?,?)", [key, value])?;
        self.tell();
        Ok(())
    }
    pub fn trust(&self, eco: &str, pattern: &str) -> Result<()> {
        self.change("trust", &format!("{eco} {pattern}"), |c| {
            c.execute("INSERT OR IGNORE INTO trust VALUES(?,?)", [eco, pattern]).map(drop)
        })
    }
    /// Adds or removes a pattern of one of the [`RULES_FOR`].
    pub fn rule(&self, kind: &str, eco: &str, pattern: &str, on: bool) -> Result<()> {
        debug_assert!(RULES_FOR.contains(&kind));
        let sql = if on { "INSERT OR IGNORE INTO rule VALUES(?,?,?)" } else { "DELETE FROM rule WHERE kind=? AND eco=? AND pattern=?" };
        self.change(&format!("{}{kind}", if on { "" } else { "no-longer-" }), &format!("{eco} {pattern}"), |c| {
            c.execute(sql, [kind, eco, pattern]).map(drop)
        })
    }
    /// The keys that signed a package or for a publisher before.
    pub fn signers(&self, eco: &str, who: &str) -> Result<Vec<String>> {
        let c = lock(&self.read);
        let mut q = c.prepare_cached("SELECT key FROM signer WHERE eco=? AND who=?")?;
        q.query_map([eco, who], |r| r.get(0))?.collect()
    }
    pub fn remember_signer(&self, eco: &str, who: &str, key: &str, now: i64) {
        self.send(Job::Signer([eco.into(), who.into(), key.into()], now));
    }
    pub fn untrust(&self, eco: &str, pattern: &str) -> Result<bool> {
        self.change("untrust", &format!("{eco} {pattern}"), |c| {
            Ok(c.execute("DELETE FROM trust WHERE eco=? AND pattern=?", [eco, pattern])? > 0)
        })
    }
    pub fn approve(&self, a: &Approval) -> Result<()> {
        self.add_approval(a, false)
    }
    fn add_approval(&self, a: &Approval, once: bool) -> Result<()> {
        let part = |p: &Option<String>| p.clone().unwrap_or_else(|| "any".into());
        let until = match a.expires {
            _ if once => " for one download".into(),
            Some(e) => format!(" until {e}"),
            None => String::new(),
        };
        self.change("allow", &format!("{} {} {}{until}", part(&a.eco), part(&a.package), part(&a.version)), |c| {
            c.execute(
                "INSERT INTO approval(eco,package,version,expires,published,once) VALUES(?,?,?,?,?,?)",
                params![a.eco, a.package, a.version, a.expires, a.published, once],
            )
            .map(drop)
        })
    }
    /// Approvals that still count: id and what it covers.
    pub fn approvals(&self, now: i64) -> Result<Vec<(i64, Approval)>> {
        self.query(
            "SELECT id, eco, package, version, expires, published FROM approval WHERE expires IS NULL OR expires > ? ORDER BY id DESC",
            [now],
            |r| {
                Ok((
                    r.get(0)?,
                    Approval { eco: r.get(1)?, package: r.get(2)?, version: r.get(3)?, expires: r.get(4)?, published: r.get(5)? },
                ))
            },
        )
    }
    pub fn revoke(&self, id: i64) -> Result<bool> {
        let what = self
            .query("SELECT concat_ws(' ', eco, package, version) FROM approval WHERE id=?", [id], |r| r.get::<_, String>(0))?
            .pop()
            .unwrap_or_default();
        self.change("revoke", &what, |c| Ok(c.execute("DELETE FROM approval WHERE id=?", [id])? > 0))
    }
    /// Ends a pause: every approval that covers all packages.
    pub fn resume(&self) -> Result<()> {
        self.change("resume", "new versions wait again", |c| {
            c.execute("DELETE FROM approval WHERE eco IS NULL AND package IS NULL AND version IS NULL", []).map(drop)
        })
    }
    /// The person has seen that this waits.
    pub fn keep_waiting(&self, eco: &str, package: &str, version: &str) -> Result<()> {
        self.flush();
        lock(&self.write).execute("UPDATE held SET quiet=1 WHERE eco=? AND package=? AND version=?", [eco, package, version])?;
        self.tell();
        Ok(())
    }
    /// Takes everything that waits off the list, without a decision. It shows again once it is asked for again.
    pub fn clear_waiting(&self, now: i64) -> Result<()> {
        self.flush();
        lock(&self.write).execute("UPDATE held SET asked=0, quiet=0, note=''", [])?;
        self.set_state(CLEARED, &now.to_string())
    }
    /// When the list of what waits was last cleared, or 0.
    pub fn cleared(&self) -> Result<i64> {
        Ok(self.state(CLEARED)?.and_then(|t| t.parse().ok()).unwrap_or(0))
    }
    /// Takes failed downloads off the list, those of one program or all. Nothing else counts them.
    pub fn forget_untrusted(&self, program: Option<&str>) -> Result<()> {
        self.flush();
        // A tool is the chain of programs that led to it, so the program is the end of it.
        lock(&self.write).execute(
            "DELETE FROM event WHERE result='untrusted' AND (?1 IS NULL OR tool=?1 OR substr(tool, -length(?1)-3) = ' > ' || ?1)",
            [program],
        )?;
        self.tell();
        Ok(())
    }
    /// Adds an agent's reason to something that waits. Asking again brings it back to attention only once.
    pub fn ask_for(&self, eco: &str, package: &str, version: &str, note: &str) -> Result<bool> {
        self.flush();
        let n = lock(&self.write).execute(
            "UPDATE held SET asked=1, note=?, last=unixepoch() WHERE eco=? AND package=? AND version=?",
            [note, eco, package, version],
        )?;
        self.tell();
        Ok(n > 0)
    }

    /// Versions the policy still holds back, what was asked for first.
    pub fn waiting(&self, now: i64) -> Result<Vec<Waiting>> {
        self.flush();
        let policy = self.policy();
        let c = self.reports.get();
        let mut q = c.prepare_cached(
            "SELECT eco, package, version, project, tool, last, published, asked, quiet, note, why,
             (SELECT u.version FROM used u WHERE u.eco=h.eco AND u.package=h.package AND u.project=h.project ORDER BY u.last DESC LIMIT 1)
             FROM held h WHERE last > ?1 ORDER BY asked DESC, last DESC",
        )?;
        let rows = q.query_map([now - 30 * DAY], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Waiting {
                    ecosystem: "",
                    package: r.get(1)?,
                    version: r.get(2)?,
                    project: r.get(3)?,
                    tool: r.get(4)?,
                    at: r.get(5)?,
                    published: r.get(6)?,
                    allowed_at: None,
                    asked: r.get(7)?,
                    quiet: r.get(8)?,
                    note: r.get(9)?,
                    why: r.get(10)?,
                    used: r.get(11)?,
                    fixes: Vec::new(),
                    publisher: String::new(),
                    held_until: None,
                },
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (id, mut w) = row?;
            let Some(eco) = by_id(&id) else { continue };
            let known = advisories(&c, &id, &w.package)?;
            let date = w.published.map_or(Date::Unknown, Date::At);
            let verdict = policy.evaluate(eco, &w.package, &w.version, date, &known, now);
            if w.why.is_empty() {
                let Verdict::Block(Reason::TooNew { .. } | Reason::UnknownDate) = verdict else { continue };
            } else if matches!(verdict, Verdict::Block(Reason::Malware { .. } | Reason::Denied))
                || !policy.needs_signature(eco.id(), &w.package, &w.version, now)
            {
                continue;
            }
            if let Some(used) = &w.used {
                let gone = |p: &advisory::Problem| !p.affects(eco, &w.version);
                w.fixes = problems(eco, &known, used).iter().filter(|p| gone(p)).map(|p| p.id().to_owned()).collect();
            }
            w.ecosystem = eco.id();
            w.allowed_at = w.published.filter(|_| w.why.is_empty()).map(|p| p + policy.min_age);
            w.publisher = eco.publisher(&w.package);
            w.held_until = self.holds.until(eco.id(), &w.package, &w.version, now);
            found.push(w);
        }
        Ok(found)
    }

    pub fn advisories(&self, eco: &dyn Ecosystem, package: &str) -> Result<Vec<Advisory>> {
        advisories(&lock(&self.read), eco.id(), package)
    }

    /// Known publish dates. They never change, so they are kept for good.
    pub fn published(&self, source: &str, package: &str) -> Result<Vec<(String, i64)>> {
        let c = lock(&self.read);
        let mut q = c.prepare_cached("SELECT version, at FROM published WHERE source=? AND package=?")?;
        q.query_map([source, package], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }
    pub fn published_at(&self, source: &str, package: &str, version: &str) -> Result<Option<i64>> {
        let c = lock(&self.read);
        c.prepare_cached("SELECT at FROM published WHERE source=? AND package=? AND version=?")?
            .query_row([source, package, version], |r| r.get(0))
            .optional()
    }
    /// Dates and checksums can come from a mirror. They count only as long as it is used.
    pub fn forget_files(&self, eco: &str, hosts: &[&str]) -> Result<()> {
        self.flush();
        let c = lock(&self.write);
        c.execute("DELETE FROM checked WHERE source=?", [eco])?;
        for h in hosts {
            c.execute("DELETE FROM published WHERE source=?", [h])?;
        }
        Ok(())
    }
    pub fn remember_published(&self, source: &str, package: &str, dates: Vec<(String, i64)>) {
        self.send(Job::Published { source: source.into(), package: package.into(), dates });
    }

    pub fn checked(&self, source: &str, package: &str, file: &str) -> Result<Option<Checked>> {
        let c = lock(&self.read);
        c.prepare_cached("SELECT version, at, exact, algorithm, digest, signed FROM checked WHERE source=? AND package=? AND file=?")?
            .query_row([source, package, file], |r| {
                let at = r.get(1)?;
                let algorithm = match r.get::<_, Option<i64>>(3)? {
                    Some(1) => Some(Algorithm::Sha1),
                    Some(2) => Some(Algorithm::Sha256),
                    Some(5) => Some(Algorithm::Sha512),
                    _ => None,
                };
                Ok(Checked {
                    version: r.get(0)?,
                    date: if r.get(2)? { Date::At(at) } else { Date::Before(at) },
                    digest: algorithm.map(|a| r.get(4).map(|d| (a, d))).transpose()?,
                    signed: r.get(5)?,
                })
            })
            .optional()
    }
    pub fn remember_checked(&self, source: &str, package: &str, file: &str, checked: Checked) {
        self.send(Job::Checked { source: source.into(), package: package.into(), file: file.into(), checked });
    }

    pub fn listing(&self, key: &str) -> Result<Option<Listing>> {
        let c = lock(&self.read);
        c.prepare_cached("SELECT etag, modified, gzip, fresh_until, body FROM listing WHERE key=?")?
            .query_row([key], |r| {
                Ok(Listing { etag: r.get(0)?, modified: r.get(1)?, gzip: r.get(2)?, fresh_until: r.get(3)?, body: r.get(4)? })
            })
            .optional()
    }
    pub fn save_listing(&self, key: &str, listing: Listing, now: i64) {
        self.send(Job::Listing(key.into(), listing, now));
    }
    pub fn refresh_listing(&self, key: &str, until: i64, now: i64) {
        self.send(Job::Fresh { key: key.into(), until, now });
    }

    pub fn record(&self, event: Event) {
        if matches!(event.result, "ok" | "warn")
            && let Err(e) = self.spend_once(event.eco, &event.package, &event.version, event.at)
        {
            guardian_log::error!("the approval for one download was not ended: {e}");
        }
        if event.result != ASKING {
            self.live.note(&event);
        }
        self.send(Job::Event(event));
        self.tell();
    }
    fn send(&self, job: Job) {
        if let Some(tx) = &*lock(&self.log) {
            // Cached data may be dropped when the disk cannot keep up. What was downloaded may not.
            match job {
                Job::Event(_) | Job::Flush(_) => drop(tx.send(job)),
                _ => drop(tx.try_send(job)),
            }
        }
    }
    /// Whether anything of this kind was ever downloaded, found on the Mac or asked for.
    pub fn seen(&self, eco: &str) -> Result<bool> {
        const ANY: &str = "SELECT EXISTS(SELECT 1 FROM used WHERE eco=?1) OR EXISTS(SELECT 1 FROM held WHERE eco=?1) OR EXISTS(SELECT 1 FROM event WHERE eco=?1)";
        Ok(self.query(ANY, [eco], |r| r.get(0))?.pop().unwrap_or(false))
    }

    /// Waits until everything recorded so far is stored.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::sync_channel(1);
        self.send(Job::Flush(tx));
        let _ = rx.recv_timeout(Duration::from_secs(10));
    }

    /// Replaces all advisories of one ecosystem with those of an OSV archive, or of its list in one file.
    pub fn import_advisories(&self, eco: &dyn Ecosystem, archive: &Path) -> std::io::Result<(usize, usize)> {
        let since = self.text_since().map_err(std::io::Error::other)?;
        let (mut rows, mut texts) = (Vec::new(), Vec::new());
        let mut keep = |p: Parsed| {
            texts.extend(p.text.map(|(day, text)| (p.id, day, text)));
            rows.extend(p.entries.into_iter().filter(|e| e.eco.id() == eco.id()).map(|e| {
                let data = serde_json::to_string(&e.advisory).unwrap_or_default();
                (e.package, e.advisory.id, data)
            }));
        };
        let bad = if eco.advisory_file().is_some() {
            advisory::read_list(archive, &since, &mut keep)
        } else {
            advisory::read_archive(archive, &since, &mut keep)
        }?;
        // In key order the table is written front to back.
        rows.sort_unstable();
        let mut c = lock(&self.write);
        let lists: Vec<&str> = eco.warning_lists().iter().map(|l| l.prefix).collect();
        let mut run = || -> Result<()> {
            let tx = c.transaction()?;
            replace_advisories(&tx, eco.id(), Replaced::AllBut(&lists), &rows)?;
            feed::keep_texts(&tx, &since, texts.iter().map(|(id, day, text)| (id.as_str(), day.as_str(), text.as_str())))?;
            tx.commit()
        };
        run().map_err(std::io::Error::other)?;
        self.epoch.fetch_add(1, Ordering::AcqRel);
        Ok((rows.len(), bad))
    }

    /// Replaces what one list of an ecosystem says with the file at `path`, which may be packed. What OSV and other
    /// lists say stays.
    pub fn import_warnings(&self, eco: &dyn Ecosystem, list: &List, path: &Path) -> std::io::Result<usize> {
        let body = unpacked(path, list.largest)?;
        let records = advisory::warned(eco, list, &body).ok_or_else(|| std::io::Error::other("the list could not be read"))?;
        let mut rows: Vec<_> = records.into_iter().map(|(p, a)| (p, a.id.clone(), serde_json::to_string(&a).unwrap_or_default())).collect();
        rows.sort_unstable();
        let c = lock(&self.write);
        let run = || -> Result<()> {
            let tx = writing(&c)?;
            replace_advisories(&tx, eco.id(), Replaced::Of(list.prefix), &rows)?;
            tx.commit()
        };
        run().map_err(std::io::Error::other)?;
        drop(c);
        self.epoch.fetch_add(1, Ordering::AcqRel);
        Ok(rows.len())
    }

    /// Whether anything of an ecosystem was ever on this Mac.
    pub fn is_used(&self, eco: &dyn Ecosystem) -> Result<bool> {
        lock(&self.read).prepare_cached("SELECT 1 FROM used WHERE eco=?")?.exists([eco.id()])
    }

    /// Another process changed the advisories.
    pub fn advisories_changed(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Applies single changed records.
    pub fn update_advisories(&self, records: &[Parsed]) -> Result<()> {
        let since = self.text_since()?;
        let mut c = lock(&self.write);
        let tx = c.transaction()?;
        for r in records {
            tx.prepare_cached("DELETE FROM advisory WHERE id=?")?.execute([&r.id])?;
            tx.prepare_cached("DELETE FROM report WHERE id=?")?.execute([&r.id])?;
            for e in &r.entries {
                let data = serde_json::to_string(&e.advisory).unwrap_or_default();
                tx.prepare_cached("INSERT OR REPLACE INTO advisory VALUES(?,?,?,?)")?.execute(params![
                    e.eco.id(),
                    e.package,
                    r.id,
                    data
                ])?;
            }
        }
        feed::keep_texts(
            &tx,
            &since,
            records.iter().filter_map(|r| r.text.as_ref().map(|(day, text)| (r.id.as_str(), day.as_str(), text.as_str()))),
        )?;
        tx.commit()?;
        self.epoch.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    /// Compares everything ever downloaded with the advisories. Returns only alerts that are new.
    pub fn find_alerts(&self, now: i64) -> Result<Vec<Alert>> {
        self.flush();
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let (mut alerts, mut merged) = (Vec::new(), false);
        {
            let marked = tx
                .prepare("SELECT DISTINCT eco, package, advisory FROM irrelevant")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<std::collections::HashSet<(String, String, String)>>>()?;
            // Only packages that have an advisory at all are read, so this stays fast with a long history.
            let mut q = tx.prepare("SELECT eco, package, version, MAX(gone = 0 AND (project != '' OR count > 0)) FROM used u WHERE EXISTS(SELECT 1 FROM advisory a WHERE a.eco=u.eco AND a.package=u.package) GROUP BY 1,2,3")?;
            let rows =
                q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?)))?;
            for row in rows {
                let (id, package, version, in_use) = row?;
                let Some(eco) = by_id(&id) else { continue };
                let all = advisories(&tx, &id, &package)?;
                let found = problems(eco, &all, &version);
                if found.is_empty() {
                    continue;
                }
                let mut told = tx
                    .prepare_cached("SELECT advisory, malware, at, done FROM alert WHERE eco=? AND package=? AND version=?")?
                    .query_map([&id, &package, &version], |r| {
                        Ok(Told { advisory: r.get(0)?, malware: r.get(1)?, at: r.get(2)?, done: r.get(3)? })
                    })?
                    .collect::<Result<Vec<_>>>()?;
                // The first of them is the one that stays.
                told.sort_by_key(|t| (!t.malware, t.at));
                for p in found {
                    let malware = p.malware();
                    let same: Vec<&Told> = told.iter().filter(|t| p.is(&t.advisory)).collect();
                    // Records that were told about one by one, before it was known that they are the same problem.
                    if let [first, more @ ..] = same.as_slice()
                        && !more.is_empty()
                    {
                        merged = true;
                        for t in more {
                            tx.prepare_cached("DELETE FROM alert WHERE eco=? AND package=? AND version=? AND advisory=?")?.execute([
                                &id,
                                &package,
                                &version,
                                &t.advisory,
                            ])?;
                        }
                        if more.iter().any(|t| t.done) {
                            tx.prepare_cached("UPDATE alert SET done=1 WHERE eco=? AND package=? AND version=? AND advisory=?")?
                                .execute([&id, &package, &version, &first.advisory])?;
                        }
                    }
                    // Told before, unless it has turned out to be malware since.
                    if !(malware || in_use) || same.first().is_some_and(|t| t.malware || !malware) {
                        continue;
                    }
                    if !malware && p.names().iter().any(|n| marked.contains(&(id.clone(), package.clone(), (*n).to_owned()))) {
                        let names = serde_json::to_string(&p.names()).unwrap_or_default();
                        if !tx.prepare_cached(&format!("SELECT {CONCERNS}"))?.query_row([&id, &package, &version, &names], |r| r.get(0))? {
                            continue;
                        }
                    }
                    if let Some(before) = same.first() {
                        tx.prepare_cached("DELETE FROM alert WHERE eco=? AND package=? AND version=? AND advisory=?")?.execute([
                            &id,
                            &package,
                            &version,
                            &before.advisory,
                        ])?;
                    }
                    let advisory = p.id().to_owned();
                    tx.prepare_cached("INSERT OR IGNORE INTO alert(eco,package,version,advisory,malware,at) VALUES(?,?,?,?,?,?)")?
                        .execute(params![id, package, version, advisory, malware, now])?;
                    alerts.push(Alert { eco: id.clone(), package: package.clone(), version: version.clone(), advisory, malware });
                }
            }
        }
        tx.commit()?;
        drop(c);
        if !alerts.is_empty() || merged {
            self.tell();
        }
        Ok(alerts)
    }

    /// Known problems in what was downloaded, the most urgent first, optionally for one project.
    pub fn findings(&self, project: Option<&str>) -> Result<Vec<Finding>> {
        self.flush();
        let exploited = self.exploited()?;
        let c = self.reports.get();
        let mut q = c.prepare_cached(
            "SELECT eco, package, version, json_group_array(project) FILTER (WHERE gone = 0), MAX(count > 0 AND gone = 0) FROM used u WHERE (?1 IS NULL OR project=?1)
             AND EXISTS(SELECT 1 FROM advisory a WHERE a.eco=u.eco AND a.package=u.package) GROUP BY eco, package, version",
        )?;
        let rows = q.query_map([project], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, bool>(4)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (id, package, version, projects, downloaded) = row?;
            let Some(eco) = by_id(&id) else { continue };
            let projects: Vec<String> =
                serde_json::from_str::<Vec<String>>(&projects).unwrap_or_default().into_iter().filter(|p| !p.is_empty()).collect();
            let all = advisories(&c, &id, &package)?;
            for p in problems(eco, &all, &version) {
                let exploited = p.names().iter().any(|c| exploited.contains(*c));
                found.push(Finding {
                    ecosystem: eco.id(),
                    package: package.clone(),
                    fixed_in: p.fixed_in(eco, &version),
                    version: version.clone(),
                    advisory: p.id().to_owned(),
                    ids: p.names().into_iter().map(str::to_owned).collect(),
                    malware: p.malware(),
                    exploited,
                    severity: p.severity(),
                    only_cached: projects.is_empty() && !downloaded,
                    projects: projects.clone(),
                });
            }
        }
        found.sort_by(|a, b| {
            (b.malware, b.exploited, b.severity).cmp(&(a.malware, a.exploited, a.severity)).then_with(|| a.package.cmp(&b.package))
        });
        Ok(found)
    }

    /// Adds what was on the Mac before, or came around us. `project` is empty for a cache.
    /// `pins` is everything the lockfiles of that project name, so what is older and missing there is not used any more.
    pub fn import(&self, eco: &str, project: &str, at: i64, pins: &[(String, String)]) -> Result<()> {
        self.flush();
        let c = lock(&self.write);
        let tx = c.unchecked_transaction()?;
        if !project.is_empty() {
            tx.execute("UPDATE used SET gone=1 WHERE eco=?1 AND project=?2 AND last <= ?3", params![eco, project, at])?;
        }
        for (package, version) in pins {
            tx.prepare_cached(
                "INSERT INTO used(eco,package,version,project,first,last,count) VALUES(?1,?2,?3,?4,?5,?5,0) ON CONFLICT DO UPDATE SET last=MAX(last,?5), gone=0",
            )?
            .execute(params![eco, package, version, project, at])?;
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// The advisories that a person marked as not relevant for a project.
    pub fn irrelevant(&self) -> Result<Vec<Irrelevant>> {
        self.query("SELECT project, eco, package, advisory, reason FROM irrelevant ORDER BY 1,2,3,4", [], |r| {
            Ok(Irrelevant { project: r.get(0)?, ecosystem: r.get(1)?, package: r.get(2)?, advisory: r.get(3)?, reason: r.get(4)? })
        })
    }

    /// Marks an advisory as not relevant for a project, or as relevant again without a reason. Both hold for every record
    /// about the same problem.
    pub fn mark_irrelevant(&self, project: &str, eco: &str, package: &str, advisory: &str, reason: Option<&str>, now: i64) -> Result<()> {
        let c = lock(&self.write);
        // It reads before it writes, so it has to hold the write lock from the start.
        let tx = writing(&c)?;
        let about = format!("{advisory} for {package} in {project}");
        let all = advisories(&tx, eco, package)?;
        let names = by_id(eco)
            .and_then(|e| problems(e, &all, "").iter().find(|p| p.is(advisory)).map(|p| serde_json::to_string(&p.names())))
            .unwrap_or_else(|| serde_json::to_string(&[advisory]))
            .unwrap_or_default();
        // One mark for a problem in a project, so that taking it back leaves none behind.
        let removed = tx.execute(
            "DELETE FROM irrelevant WHERE project=? AND eco=? AND package=? AND advisory IN (SELECT value FROM json_each(?))",
            [project, eco, package, &names],
        )?;
        if let Some(reason) = reason {
            tx.execute("INSERT OR REPLACE INTO irrelevant VALUES(?,?,?,?,?,?)", params![project, eco, package, advisory, reason, now])?;
            // Nobody needs to be told any more, unless another project has it too.
            let versions = tx
                .prepare("SELECT DISTINCT version FROM alert WHERE eco=? AND package=? AND advisory IN (SELECT value FROM json_each(?)) AND malware=0 AND done=0")?
                .query_map([eco, package, &names], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>>>()?;
            for v in versions {
                tx.execute(
                    &format!("UPDATE alert SET done=1 WHERE eco=?1 AND package=?2 AND version=?3 AND advisory IN (SELECT value FROM json_each(?4)) AND malware=0 AND NOT {CONCERNS}"),
                    [eco, package, &v, &names],
                )?;
            }
            audit(&tx, "not-relevant", &format!("{about}: {reason}"))?;
        } else if removed > 0 {
            audit(&tx, "relevant-again", &about)?;
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Notes which projects have no folder any more, and since when. Nobody waits for a download there.
    pub fn note_deleted(&self, projects: &[String], now: i64) -> Result<()> {
        let list = serde_json::to_string(projects).unwrap_or_default();
        let c = lock(&self.write);
        let tx = c.unchecked_transaction()?;
        let changed = tx.execute("DELETE FROM deleted WHERE path NOT IN (SELECT value FROM json_each(?))", [&list])?
            + tx.execute("INSERT OR IGNORE INTO deleted SELECT value, ?2 FROM json_each(?1)", params![list, now])?
            + tx.execute("DELETE FROM held WHERE project IN (SELECT value FROM json_each(?))", [&list])?;
        tx.commit()?;
        drop(c);
        if changed > 0 {
            self.tell();
        }
        Ok(())
    }

    /// Lets go of a project whose folder was deleted a while ago. What it used stays known without it, only for the case that it turns
    /// out to be malware later. Known malware keeps its folder, since it tells where it ran.
    pub fn forget_project(&self, project: &str) -> Result<()> {
        if project.is_empty() {
            return Ok(());
        }
        self.flush();
        let c = lock(&self.write);
        let tx = c.unchecked_transaction()?;
        const HARMLESS: &str = "project=?1 AND NOT EXISTS(SELECT 1 FROM alert a WHERE a.malware=1 AND a.eco=used.eco AND a.package=used.package AND a.version=used.version)";
        // The count is 0, or it would look like a use without a project.
        tx.execute(
            &format!("INSERT INTO used(eco,package,version,project,first,last,count,gone) SELECT eco,package,version,'',first,last,0,1 FROM used WHERE {HARMLESS} ON CONFLICT DO UPDATE SET first=MIN(first,excluded.first), last=MAX(last,excluded.last)"),
            [project],
        )?;
        let removed = tx.execute(&format!("DELETE FROM used WHERE {HARMLESS}"), [project])?;
        // What its versions stood for stays, without the name.
        tx.execute("INSERT INTO stamp SELECT eco, package, version, stands_for, '', seen, dated FROM stamp WHERE project=? ON CONFLICT DO UPDATE SET seen=MIN(seen, excluded.seen), dated=MIN(dated, excluded.dated)", [project])?;
        tx.execute("DELETE FROM stamp WHERE project=?", [project])?;
        tx.commit()?;
        drop(c);
        if removed > 0 {
            self.tell();
        }
        Ok(())
    }

    /// Forgets what was found out about a folder, but nothing that a person chose.
    pub fn forget_folder(&self, path: &str) -> Result<()> {
        lock(&self.write).execute("DELETE FROM folder WHERE path=? AND name='' AND kind!='chosen' AND archived=0", [path])?;
        Ok(())
    }

    /// After an import: what was known before is listed, but only malware is news.
    pub fn imported(&self, now: i64) -> Result<()> {
        self.find_alerts(now)?;
        lock(&self.write).execute("UPDATE alert SET done=1 WHERE malware=0 AND at=?", [now])?;
        self.tell();
        Ok(())
    }

    /// Advisories for a package, a number or words, the closest names first. Reads everything, so it has a connection
    /// of its own: downloads must never wait for it.
    pub fn search_advisories(&self, text: &str, eco: Option<&str>, limit: usize) -> Result<Vec<(String, String, Advisory)>> {
        let c = Connection::open_with_flags(&self.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let like = format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = c.prepare(
            "SELECT eco, package, id, data FROM advisory WHERE (?1 IS NULL OR eco = ?1) AND (package LIKE ?2 ESCAPE '\\' OR id LIKE ?2 ESCAPE '\\'
               OR (data LIKE ?2 ESCAPE '\\' AND (data ->> '$.t' LIKE ?2 ESCAPE '\\' OR data ->> '$.c' LIKE ?2 ESCAPE '\\')))
             ORDER BY package = ?3 COLLATE NOCASE DESC, package LIKE ?2 ESCAPE '\\' DESC, length(package), package, id DESC LIMIT ?4",
        )?;
        q.query_map(params![eco, like, text, limit as i64], |r| {
            let mut a: Advisory = serde_json::from_str(r.get_ref(3)?.as_str()?)
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, e.into()))?;
            a.id = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, a))
        })?
        .collect()
    }

    /// What is coming through right now, second by second. Never reads the database.
    pub fn live(&self, now: i64) -> live::Snapshot {
        self.live.look(now)
    }

    /// Runs a query for reports that has as many words to look for as it needs.
    pub fn query_words<T>(&self, sql: &str, words: &[&str], row: impl FnMut(&rusqlite::Row) -> Result<T>) -> Result<Vec<T>> {
        self.reports.get().prepare_cached(sql)?.query_map(rusqlite::params_from_iter(words), row)?.collect()
    }

    /// Runs a query for reports.
    pub fn query<T>(&self, sql: &str, args: impl rusqlite::Params, row: impl FnMut(&rusqlite::Row) -> Result<T>) -> Result<Vec<T>> {
        self.reports.get().prepare_cached(sql)?.query_map(args, row)?.collect()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        lock(&self.log).take();
        if let Some(t) = lock(&self.logger).take() {
            let _ = t.join();
        }
    }
}

/// Which records of an ecosystem a new file replaces. Each list starts its IDs with a prefix of its own, so reading one
/// anew leaves the others and the records of OSV alone, and the other way round.
enum Replaced<'a> {
    /// All but those of the lists with these prefixes.
    AllBut(&'a [&'a str]),
    /// Those of the list with this prefix.
    Of(&'a str),
}

/// `rows` are package, ID and data.
fn replace_advisories(c: &Connection, eco: &str, replaced: Replaced, rows: &[(String, String, String)]) -> Result<()> {
    match replaced {
        Replaced::AllBut([]) => c.execute("DELETE FROM advisory WHERE eco=?", [eco])?,
        Replaced::AllBut(lists) => c.execute(
            "DELETE FROM advisory WHERE eco=?1 AND NOT EXISTS(SELECT 1 FROM json_each(?2) WHERE substr(advisory.id, 1, length(value)) = value)",
            params![eco, serde_json::to_string(lists).unwrap_or_default()],
        )?,
        Replaced::Of(prefix) => c.execute("DELETE FROM advisory WHERE eco=?1 AND substr(id, 1, length(?2)) = ?2", [eco, prefix])?,
    };
    let mut insert = c.prepare("INSERT OR REPLACE INTO advisory VALUES(?,?,?,?)")?;
    for (package, id, data) in rows {
        insert.execute(params![eco, package, id, data])?;
    }
    Ok(())
}

/// A file that may be packed, as long as it is no larger than `most`, packed or not.
fn unpacked(path: &Path, most: usize) -> std::io::Result<Vec<u8>> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let packed = std::io::BufRead::fill_buf(&mut file)?.starts_with(&[0x1f, 0x8b]);
    use std::io::Read as _;
    let text: Box<dyn std::io::Read> = if packed { Box::new(flate2::bufread::GzDecoder::new(file)) } else { Box::new(file) };
    let mut body = Vec::new();
    text.take(most as u64 + 1).read_to_end(&mut body)?;
    if body.len() > most {
        return Err(std::io::Error::other("the file is larger than it should be"));
    }
    Ok(body)
}

fn advisories(c: &Connection, eco: &str, package: &str) -> Result<Vec<Advisory>> {
    let mut q = c.prepare_cached("SELECT id, data FROM advisory WHERE eco=? AND package=?")?;
    let rows = q.query_map([eco, package], |r| {
        let mut a: Advisory = serde_json::from_str(r.get_ref(1)?.as_str()?)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, e.into()))?;
        a.id = r.get(0)?;
        Ok(a)
    })?;
    rows.collect()
}

/// One line of the audit history.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Entry {
    pub id: i64,
    pub at: i64,
    pub actor: String,
    pub action: String,
    pub detail: String,
    pub hash: String,
}

thread_local! {
    static ACTOR: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Runs `f` in the name of someone. Changes outside of this are the service's own.
pub fn acting<T>(who: &str, f: impl FnOnce() -> T) -> T {
    struct Restore(String);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTOR.with_borrow_mut(|a| std::mem::swap(a, &mut self.0));
        }
    }
    let _restore = Restore(ACTOR.replace(who.to_owned()));
    f()
}

/// State: a checksum over all rules, the first broken line of the history that was told, and when something was last changed from outside.
const RULES: &str = "rules";
const BROKEN: &str = "history_broken";
const OUTSIDE: &str = "changed_outside";

/// Whether a state decides what is allowed.
fn is_rule(key: &str) -> bool {
    key.starts_with("mirror ") || matches!(key, "fingerprints" | "pin")
}

fn rules(c: &Connection) -> Result<String> {
    let all: String = c.query_row(
        "SELECT json_array(
            (SELECT json_group_array(json_array(key, value)) FROM (SELECT * FROM setting ORDER BY key)),
            (SELECT json_group_array(json_array(eco, pattern)) FROM (SELECT * FROM trust ORDER BY eco, pattern)),
            (SELECT json_group_array(json_array(kind, eco, pattern)) FROM (SELECT * FROM rule ORDER BY kind, eco, pattern)),
            (SELECT json_group_array(json_array(id, eco, package, version, expires)) FROM (SELECT * FROM approval ORDER BY id)),
            (SELECT json_group_array(json_array(key, value)) FROM (SELECT * FROM state WHERE key LIKE 'mirror %' OR key IN ('fingerprints', 'pin') ORDER BY key)),
            (SELECT json_group_array(json_array(eco, address, state, wait)) FROM (SELECT * FROM repository WHERE state != '' OR wait != 1 ORDER BY eco, address)))",
        [],
        |r| r.get(0),
    )?;
    // Added only when there are any, so the checksum of a database from before stays the same.
    let secrets: Option<String> =
        c.query_row("SELECT group_concat(json_array(id, everywhere), ',') FROM (SELECT * FROM commit_allowed ORDER BY id)", [], |r| {
            r.get(0)
        })?;
    let dates: Option<String> = c.query_row(
        "SELECT group_concat(json_array(id, published), ',') FROM (SELECT * FROM approval WHERE published IS NOT NULL ORDER BY id)",
        [],
        |r| r.get(0),
    )?;
    Ok(digest(&(all + &secrets.unwrap_or_default() + &dates.map(|d| format!("dates {d}")).unwrap_or_default())))
}

fn state(c: &Connection, key: &str) -> Result<Option<String>> {
    c.query_row("SELECT value FROM state WHERE key=?", [key], |r| r.get(0)).optional()
}
fn put(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.execute("INSERT OR REPLACE INTO state VALUES(?,?)", [key, value]).map(drop)
}

/// A transaction that reads before it writes. It has to claim the write at once: if the log wrote in between, SQLite
/// would refuse the write without waiting.
fn writing(c: &Connection) -> Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)
}

fn remember_rules(c: &Connection) -> Result<()> {
    put(c, RULES, &rules(c)?)
}
/// Whether the rules are not the ones this program left.
fn notice_rules(c: &Connection) -> Result<bool> {
    let differ = match state(c, RULES)? {
        Some(before) => before != rules(c)?,
        None => false,
    };
    if differ {
        changed_outside(c, "the rules")?;
    }
    Ok(differ)
}
fn changed_outside(c: &Connection, what: &str) -> Result<()> {
    audit(c, "changed-outside", &format!("something else changed {what}"))?;
    let now: i64 = c.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    put(c, OUTSIDE, &now.to_string())
}

fn digest(text: &str) -> String {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Covers the line before as well, so changing or removing one breaks every later one.
fn seal(before: &str, at: i64, actor: &str, action: &str, detail: &str) -> String {
    digest(&serde_json::json!([before, at, actor, action, detail]).to_string())
}

fn audit(c: &Connection, action: &str, detail: &str) -> Result<()> {
    let actor = ACTOR.with_borrow(|a| if a.is_empty() { "the service".to_owned() } else { a.clone() });
    let (id, before) = c
        .query_row("SELECT id, hash FROM audit ORDER BY id DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or((0i64, String::new()));
    let at: i64 = c.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    c.execute(
        "INSERT INTO audit VALUES(?,?,?,?,?,?)",
        params![id + 1, at, actor, action, detail, seal(&before, at, &actor, action, detail)],
    )?;
    guardian_log::info!(actor, action, detail, "changed");
    Ok(())
}

fn load_policy(c: &Connection) -> Result<Policy> {
    let setting = |k: &str| c.query_row("SELECT value FROM setting WHERE key=?", [k], |r| r.get::<_, i64>(0)).optional();
    let default = Policy::default();
    let trusted = c
        .prepare("SELECT eco, pattern FROM trust")?
        .query_map([], |r| Ok(Trust { eco: r.get(0)?, pattern: r.get(1)? }))?
        .collect::<Result<_>>()?;
    let approvals = c
        .prepare("SELECT eco, package, version, expires, published FROM approval")?
        .query_map([], |r| {
            Ok(Approval { eco: r.get(0)?, package: r.get(1)?, version: r.get(2)?, expires: r.get(3)?, published: r.get(4)? })
        })?
        .collect::<Result<_>>()?;
    let rule = |kind: &str| -> Result<Vec<Trust>> {
        c.prepare("SELECT eco, pattern FROM rule WHERE kind=?")?
            .query_map([kind], |r| Ok(Trust { eco: r.get(0)?, pattern: r.get(1)? }))?
            .collect()
    };
    let chosen = |what: &str, usual: fn(&dyn Ecosystem) -> bool| -> Result<Vec<String>> {
        let all = setting(what)?;
        let on = |e: &&dyn Ecosystem| Ok(setting(&format!("{what}:{}", e.id()))?.or(all).map_or(usual(*e), |v| v != 0));
        ALL.iter().filter_map(|e| on(e).map(|on| on.then(|| e.id().to_owned())).transpose()).collect()
    };
    let patient = chosen("wait", |e| e.waits())?;
    Ok(Policy {
        // Asking for what nobody can have would block the whole ecosystem.
        signed: chosen("signed", |_| false)?.into_iter().filter(|id| by_id(id).is_some_and(|e| e.signed_by().is_some())).collect(),
        hasty: ALL.iter().map(|e| e.id()).filter(|e| !patient.iter().any(|p| p == e)).map(str::to_owned).collect(),
        direct: chosen("direct", |_| false)?,
        min_age: setting("min_age")?.unwrap_or(default.min_age),
        block_critical: setting("block_critical")?.is_none_or(|v| v != 0),
        block_high: setting("block_high")?.is_some_and(|v| v != 0),
        off: setting("off")?.is_some_and(|v| v != 0),
        require_https: setting("require_https")?.is_none_or(|v| v != 0),
        old_signatures: setting("old_signatures")?.is_some_and(|v| v != 0),
        trusted,
        denied: rule(DENY)?,
        unsigned: rule(UNSIGNED)?,
        approvals,
    })
}

/// Stores jobs in the order they came. Those that queue up during a write go into the next one together.
fn log(c: &mut Connection, rx: &mpsc::Receiver<Job>) {
    let mut written = 0;
    while let Ok(first) = rx.recv() {
        let mut jobs = vec![first];
        while jobs.len() < 1024 && !matches!(jobs.last(), Some(Job::Flush(_))) {
            match rx.try_recv() {
                Ok(job) => jobs.push(job),
                Err(_) => break,
            }
        }
        if let Err(e) = store(c, &jobs, &mut written) {
            guardian_log::error!("the database could not be written: {e}");
        }
        for job in jobs {
            if let Job::Flush(done) = job {
                let _ = done.send(());
            }
        }
    }
}

fn store(c: &mut Connection, jobs: &[Job], written: &mut i64) -> Result<()> {
    let tx = c.transaction()?;
    for job in jobs {
        match job {
            Job::Event(e) => {
                let (held, asking) = (e.result == HELD, e.result == ASKING);
                let why = if asking { e.detail.as_str() } else { e.result };
                if held || asking || matches!(e.result, "too-new" | "unknown-date" | "unsigned" | "other-signer") {
                    tx.prepare_cached(
                        "INSERT INTO held(eco,package,version,project,tool,first,last,published,asked,why) VALUES(?1,?2,?3,?4,?5,?6,?6,?7,?8,?9)
                         ON CONFLICT DO UPDATE SET last=?6, tool=?5, published=coalesce(?7, published), asked=max(asked, ?8), why=?9",
                    )?
                    .execute(params![e.eco, e.package, e.version, e.project, e.tool, e.at, e.published, !held, if matches!(why, "unsigned" | "other-signer") { why } else { "" }])?;
                }
                if held || asking {
                    continue;
                }
                tx.prepare_cached(
                    "INSERT INTO event(at,eco,package,version,result,detail,project,tool,file,bytes) VALUES(?,?,?,?,?,?,?,?,?,?)",
                )?
                .execute(params![e.at, e.eco, e.package, e.version, e.result, e.detail, e.project, e.tool, e.file, e.bytes])?;
                if matches!(e.result, "ok" | "warn") {
                    tx.prepare_cached("INSERT INTO used(eco,package,version,project,first,last,count) VALUES(?1,?2,?3,?4,?5,?5,1) ON CONFLICT DO UPDATE SET last=?5, count=count+1, gone=0")?
                        .execute(params![e.eco, e.package, e.version, e.project, e.at])?;
                }
                if e.result == "ok" || e.result == "warn" {
                    // A signature turned up, or its key is known by now.
                    tx.prepare_cached("DELETE FROM held WHERE why != '' AND eco=? AND package=? AND version=?")?
                        .execute(params![e.eco, e.package, e.version])?;
                }
                if tx.last_insert_rowid() % 4096 == 0 {
                    tx.execute("DELETE FROM event WHERE at < ?", [e.at - 365 * DAY])?;
                    tx.execute("DELETE FROM held WHERE last < ?", [e.at - 60 * DAY])?;
                }
            }
            Job::Published { source, package, dates } => {
                let mut q = tx.prepare_cached("INSERT OR IGNORE INTO published VALUES(?,?,?,?)")?;
                for (version, at) in dates {
                    q.execute(params![source, package, version, at])?;
                }
            }
            Job::Checked { source, package, file, checked } => {
                let (at, exact) = match checked.date {
                    Date::At(t) => (t, true),
                    Date::Before(t) => (t, false),
                    Date::Unknown => continue,
                };
                let algorithm = checked.digest.as_ref().map(|(a, _)| match a {
                    Algorithm::Md5 => 0,
                    Algorithm::Sha1 => 1,
                    Algorithm::Sha256 => 2,
                    Algorithm::Sha512 => 5,
                });
                tx.prepare_cached("INSERT OR REPLACE INTO checked(source,package,file,version,at,exact,algorithm,digest,signed) VALUES(?,?,?,?,?,?,?,?,?)")?
                    .execute(params![source, package, file, checked.version, at, exact, algorithm, checked.digest.as_ref().map(|d| &d.1), checked.signed])?;
            }
            Job::Signer([eco, who, key], now) => {
                tx.prepare_cached("INSERT OR IGNORE INTO signer VALUES(?,?,?,?)")?.execute(params![eco, who, key, now])?;
            }
            Job::Listing(key, l, now) => {
                tx.prepare_cached("INSERT OR REPLACE INTO listing(key,etag,modified,gzip,fresh_until,used,body) VALUES(?,?,?,?,?,?,?)")?
                    .execute(params![key, l.etag, l.modified, l.gzip, l.fresh_until, now, l.body])?;
                *written += l.body.len() as i64;
            }
            Job::Fresh { key, until, now } => {
                tx.prepare_cached("UPDATE listing SET fresh_until=?, used=? WHERE key=?")?.execute(params![until, now, key])?;
            }
            Job::Flush(_) => {}
        }
    }
    // Checking the size reads the whole table, so do it only after 16 MB of new data.
    if *written > 16 << 20 {
        *written = 0;
        tx.execute(
            "DELETE FROM listing WHERE id IN (SELECT id FROM (SELECT id, SUM(length(body)) OVER (ORDER BY used DESC, id DESC) AS total FROM listing) WHERE total > ?)",
            [LISTING_LIMIT],
        )?;
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        (dir, store)
    }
    fn used(package: &str, version: &str, at: i64) -> Event {
        Event { at, eco: "npm", package: package.into(), version: version.into(), result: "ok", project: "/p".into(), ..Default::default() }
    }

    /// A record about `a` 1.0.0, fixed in `fixed`, that also goes by `aliases`.
    fn report(id: &str, aliases: &str, severity: &str, fixed: &str) -> Parsed {
        let body = format!(
            r#"{{"id":"{id}","aliases":[{aliases}],"database_specific":{{"severity":"{severity}"}},"affected":[{{"package":{{"ecosystem":"npm","name":"a"}},"ranges":[{{"type":"SEMVER","events":[{{"introduced":"0"}},{{"fixed":"{fixed}"}}]}}]}}]}}"#
        );
        advisory::parse(body.as_bytes()).unwrap()
    }

    /// One package a line.
    fn lines(body: &[u8]) -> Option<Vec<guardian_registry::Warning>> {
        let text = std::str::from_utf8(body).ok()?;
        let warning = |p: &str| guardian_registry::Warning { package: p.into(), versions: vec![], malware: true, why: "Listed".into() };
        Some(text.lines().map(warning).collect())
    }

    #[test]
    fn a_list_and_osv_leave_each_other_alone() {
        let (dir, s) = temp();
        let eco = by_id("vscode").unwrap();
        let list = List { key: "t", prefix: "TEST-", url: "", page: "", largest: 100, read: lines };
        let path = dir.path().join("list");
        let load = |body: &[u8]| {
            std::fs::write(&path, body).unwrap();
            s.import_warnings(eco, &list, &path)
        };
        let ids = |package: &str| s.advisories(eco, package).unwrap().into_iter().map(|a| a.id).collect::<Vec<_>>();
        let record = br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"VSCode","name":"a.b"}}]}"#;
        s.update_advisories(&[advisory::parse(record).unwrap()]).unwrap();
        assert_eq!(load(b"A.B\nc.d").unwrap(), 2);
        assert_eq!((ids("a.b"), ids("c.d")), (vec!["MAL-1".to_owned(), "TEST-a.b".into()], vec!["TEST-c.d".to_owned()]));
        // A new copy replaces what the list said before, and nothing else.
        assert_eq!(load(b"c.d").unwrap(), 1);
        assert_eq!(ids("a.b"), ["MAL-1"]);
        // What cannot be read, names nothing or is too large takes nothing away.
        for bad in [&b""[..], b"\xff", "e.f\n".repeat(26).as_bytes()] {
            assert!(load(bad).is_err());
            assert_eq!((ids("c.d"), ids("e.f")), (vec!["TEST-c.d".to_owned()], vec![]));
        }
        // Read anew, OSV's records leave those of the lists.
        replace_advisories(&lock(&s.write), "vscode", Replaced::AllBut(&["TEST-"]), &[]).unwrap();
        assert_eq!((ids("a.b"), ids("c.d")), (vec![], vec!["TEST-c.d".to_owned()]));
        replace_advisories(&lock(&s.write), "vscode", Replaced::AllBut(&[]), &[]).unwrap();
        assert!(ids("c.d").is_empty(), "without lists, all of an ecosystem is replaced");
    }

    #[test]
    fn a_problem_with_several_records_is_told_about_once() {
        let (_dir, s) = temp();
        s.record(used("a", "1.0.0", 1));
        let open = |s: &Store| s.query("SELECT advisory FROM alert WHERE done=0", [], |r| r.get::<_, String>(0)).unwrap();
        // As it was stored before aliases were kept: two records, and nothing that connects them.
        s.update_advisories(&[report("GHSA-1", "", "LOW", "1.1.0"), report("PYSEC-1", "", "HIGH", "1.2.0")]).unwrap();
        assert_eq!(s.find_alerts(10).unwrap().len(), 2);
        s.update_advisories(&[report("PYSEC-1", r#""GHSA-1""#, "HIGH", "1.2.0")]).unwrap();
        assert!(s.find_alerts(20).unwrap().is_empty());
        assert_eq!(open(&s), ["GHSA-1"], "one of the two is left");
        let f = s.findings(None).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].advisory.as_str(), f[0].severity, f[0].fixed_in.as_deref()), ("GHSA-1", Severity::High, Some("1.2.0")));
        assert_eq!(f[0].ids, ["GHSA-1", "PYSEC-1"]);

        // One that comes later is nothing new, unless it says that it is malware.
        s.update_advisories(&[report("X-1", r#""PYSEC-1""#, "CRITICAL", "1.3.0")]).unwrap();
        assert!(s.find_alerts(30).unwrap().is_empty());
        s.update_advisories(&[report("MAL-1", r#""X-1""#, "LOW", "9.0.0")]).unwrap();
        let alerts = s.find_alerts(40).unwrap();
        assert_eq!(alerts.iter().map(|a| (a.advisory.as_str(), a.malware)).collect::<Vec<_>>(), [("MAL-1", true)]);
        assert_eq!(open(&s), ["MAL-1"]);
        assert!(s.find_alerts(50).unwrap().is_empty());
    }

    #[test]
    fn a_mark_holds_for_every_record_of_a_problem() {
        let (_dir, s) = temp();
        s.record(used("a", "1.0.0", 1));
        // Marked before the two were known to be the same.
        s.update_advisories(&[report("GHSA-1", "", "LOW", "1.1.0"), report("PYSEC-1", "", "LOW", "1.1.0")]).unwrap();
        s.mark_irrelevant("/p", "npm", "a", "PYSEC-1", Some("not called"), 5).unwrap();
        s.update_advisories(&[report("PYSEC-1", r#""GHSA-1""#, "LOW", "1.1.0")]).unwrap();
        assert!(s.find_alerts(10).unwrap().is_empty(), "the old mark covers the other record");
        // Taking it back under the other name leaves nothing behind.
        s.mark_irrelevant("/p", "npm", "a", "GHSA-1", None, 20).unwrap();
        assert!(s.irrelevant().unwrap().is_empty());
        assert_eq!(s.find_alerts(30).unwrap().len(), 1);
        s.mark_irrelevant("/p", "npm", "a", "GHSA-1", Some("not called"), 40).unwrap();
        assert!(s.query("SELECT 1 FROM alert WHERE done=0", [], |r| r.get::<_, i64>(0)).unwrap().is_empty());
    }

    /// A question that takes a while, as the figures of a year do.
    const SLOW: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 8000000) SELECT COUNT(*) FROM n";

    #[test]
    fn a_slow_report_makes_neither_a_decision_nor_another_report_wait() {
        let (_dir, store) = temp();
        let store = Arc::new(store);
        let busy = {
            let store = store.clone();
            thread::spawn(move || {
                let start = std::time::Instant::now();
                store.query(SLOW, [], |r| r.get::<_, i64>(0)).unwrap();
                start.elapsed()
            })
        };
        // Until it is running.
        thread::sleep(Duration::from_millis(100));
        let start = std::time::Instant::now();
        // What the proxy asks while it decides, and a second report.
        assert_eq!(store.published_at("registry.npmjs.org", "a", "1.0.0").unwrap(), None);
        assert!(store.signers("npm", "someone").unwrap().is_empty());
        assert_eq!(store.query("SELECT 1", [], |r| r.get::<_, i64>(0)).unwrap(), [1]);
        let quick = start.elapsed();
        let slow = busy.join().unwrap();
        assert!(slow > Duration::from_millis(300), "the question has to take a while for this to show anything: {slow:?}");
        assert!(quick < slow / 4, "answered in {quick:?} while the slow one took {slow:?}");
    }

    #[test]
    fn advisories_are_found_by_name_number_and_words() {
        let (_dir, s) = temp();
        let record = |id: &str, package: &str, more: &str| {
            advisory::parse(format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"npm","name":"{package}"}},"ranges":[{{"type":"SEMVER","events":[{{"introduced":"0"}},{{"fixed":"2.0.0"}}]}}]}}]{more}}}"#).as_bytes()).unwrap()
        };
        s.update_advisories(&[
            record("GHSA-1", "left_pad", r#","summary":"Reads files outside the folder","aliases":["CVE-2026-1","PYSEC-1"]"#),
            record("GHSA-2", "left_pad-extra", r#","details":"\n## A crash\nmore""#),
            record("MAL-1", "leftXpad", r#","summary":"Malicious code in leftXpad""#),
        ])
        .unwrap();
        let find = |t: &str| s.search_advisories(t, None, 10).unwrap().into_iter().map(|(_, _, a)| a.id).collect::<Vec<_>>();
        assert_eq!(find("left_pad"), ["GHSA-1", "GHSA-2"], "the exact name first, and _ is no wildcard");
        assert_eq!(find("cve-2026-1"), ["GHSA-1"]);
        assert_eq!(find("outside the"), ["GHSA-1"]);
        assert_eq!(find("mal-1"), ["MAL-1"]);
        assert!(find("introduced").is_empty() && find("PYSEC").is_empty());
        let all = s.search_advisories("left", Some("npm"), 10).unwrap();
        assert_eq!(all.iter().find(|a| a.2.id == "GHSA-2").unwrap().2.summary, "A crash");
        assert!(s.search_advisories("left", Some("cargo"), 10).unwrap().is_empty());
    }

    #[test]
    fn the_history_names_everyone_and_shows_when_it_was_changed() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("h.db")).unwrap();
        s.set("min_age", 86_400).unwrap();
        acting("a person", || s.trust("npm", "@a/*")).unwrap();
        s.audit("start", "").unwrap();
        let (h, broken) = s.history(0).unwrap();
        assert_eq!(
            h.iter().map(|e| (e.actor.as_str(), e.action.as_str())).collect::<Vec<_>>(),
            [("the service", "start"), ("a person", "trust"), ("the service", "setting")]
        );
        assert_eq!((h[2].detail.as_str(), broken), ("min_age from the default to 86400", None));
        for (change, id) in [("UPDATE audit SET detail='npm @b/*' WHERE id=2", 2), ("DELETE FROM audit WHERE id=1", 2)] {
            lock(&s.write).execute(change, []).unwrap();
            assert_eq!(s.history(0).unwrap().1, Some(id), "{change}");
        }
    }

    #[test]
    fn an_import_adds_what_was_there_and_notices_what_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let bad = r#"{"id":"GHSA-1","affected":[{"package":{"ecosystem":"npm","name":"a"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"2.0.0"}]}]}]}"#;
        s.update_advisories(&[crate::advisory::parse(bad.as_bytes()).unwrap()]).unwrap();
        s.record(used("a", "1.0.0", 10));
        let pin = |v: &str| vec![("a".to_owned(), v.to_owned())];
        s.import("npm", "/p", 5, &pin("2.0.0")).unwrap();
        assert_eq!(s.findings(None).unwrap().len(), 1, "downloaded after the lockfile was written");
        s.import("npm", "/p", 20, &pin("2.0.0")).unwrap();
        assert!(s.findings(None).unwrap()[0].projects.is_empty(), "the lockfile has the fixed version now");
        s.import("npm", "", 20, &pin("1.5.0")).unwrap();
        assert!(s.findings(None).unwrap().iter().all(|f| f.only_cached));
        let evil = r#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"npm","name":"evil"},"versions":["1.0.0"]}]}"#;
        s.update_advisories(&[crate::advisory::parse(evil.as_bytes()).unwrap()]).unwrap();
        s.import("npm", "/q", 20, &pin("1.2.0")).unwrap();
        s.import("npm", "", 20, &[("evil".to_owned(), "1.0.0".to_owned())]).unwrap();
        s.imported(50).unwrap();
        assert!(s.find_alerts(60).unwrap().is_empty());
        assert_eq!(
            s.query("SELECT package FROM alert WHERE done=0", [], |r| r.get::<_, String>(0)).unwrap(),
            ["evil"],
            "only malware is news"
        );
        s.record(used("a", "1.0.0", 30));
        assert!(s.findings(None).unwrap().iter().any(|f| f.version == "1.0.0" && f.projects == ["/p"]), "it came back");
        s.forget_project("/p").unwrap();
        s.import("npm", "/q", 40, &[("evil".to_owned(), "1.0.0".to_owned()), ("later".to_owned(), "1.0.0".to_owned())]).unwrap();
        s.forget_project("/q").unwrap();
        assert_eq!(
            s.query("SELECT package FROM used WHERE project!=''", [], |r| r.get::<_, String>(0)).unwrap(),
            ["evil"],
            "only malware keeps its folder"
        );
        assert!(s.findings(None).unwrap().iter().all(|f| f.malware || f.projects.is_empty() && f.only_cached));
        let later = r#"{"id":"MAL-2","affected":[{"package":{"ecosystem":"npm","name":"later"},"versions":["1.0.0"]}]}"#;
        s.update_advisories(&[crate::advisory::parse(later.as_bytes()).unwrap()]).unwrap();
        assert_eq!(
            s.find_alerts(70).unwrap().iter().map(|a| a.package.as_str()).collect::<Vec<_>>(),
            ["later"],
            "still noticed without its folder"
        );
        drop(s);
        Store::open(&dir.path().join("t.db")).unwrap();
    }

    #[test]
    fn alerts_once_when_something_used_turns_bad() {
        let (_dir, s) = temp();
        s.record(used("a", "1.0.0", 1));
        s.record(used("a", "1.0.0", 2));
        s.record(used("a", "2.0.0", 2));
        assert_eq!(s.find_alerts(3).unwrap(), []);
        let mal = |body: &str| advisory::parse(body.as_bytes()).unwrap();
        s.update_advisories(&[mal(r#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.0"]}]}"#)])
            .unwrap();
        let expected = Alert { eco: "npm".into(), package: "a".into(), version: "1.0.0".into(), advisory: "MAL-1".into(), malware: true };
        assert_eq!(s.find_alerts(4).unwrap(), [expected]);
        assert_eq!(s.find_alerts(5).unwrap(), []);
        let f = s.findings(Some("/p")).unwrap();
        assert_eq!((f.len(), f[0].malware, &f[0].projects[..]), (1, true, &["/p".to_owned()][..]));
        assert_eq!(s.findings(Some("/q")).unwrap(), []);
        assert_eq!(
            s.query("SELECT count, first, last FROM used WHERE version='1.0.0'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap(),
            [(2, 1, 2)]
        );
        s.update_advisories(&[mal(r#"{"id":"MAL-1","withdrawn":"x"}"#)]).unwrap();
        assert!(s.advisories(by_id("npm").unwrap(), "a").unwrap().is_empty());
    }

    #[test]
    fn policy_changes_apply_at_once_and_survive_a_restart() {
        let (dir, s) = temp();
        let before = s.epoch();
        s.set("min_age", 3 * DAY).unwrap();
        s.trust("npm", "@a/*").unwrap();
        s.approve(&Approval { eco: Some("npm".into()), package: Some("b".into()), version: None, expires: Some(9), published: None })
            .unwrap();
        assert!(s.epoch() > before);
        drop(s);
        let p = Store::open(&dir.path().join("t.db")).unwrap().policy();
        assert_eq!((p.min_age, p.trusted.len(), p.approvals.len()), (3 * DAY, 1, 1));
    }

    #[test]
    fn listings_and_dates_are_kept() {
        let (_dir, s) = temp();
        let l = Listing { etag: Some("e".into()), modified: None, gzip: false, fresh_until: 5, body: vec![1, 2] };
        s.save_listing("k", l, 1);
        s.refresh_listing("k", 9, 2);
        s.remember_published("h", "a:b", vec![("1".into(), 7)]);
        s.flush();
        let l = s.listing("k").unwrap().unwrap();
        assert_eq!((l.fresh_until, l.body), (9, vec![1, 2]));
        assert_eq!(s.published_at("h", "a:b", "1").unwrap(), Some(7));
        assert_eq!(s.published("h", "a:b").unwrap().len(), 1);
    }

    #[test]
    fn notices_changes_from_outside_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let s = Store::open(&path).unwrap();
        let told = || s.history(0).unwrap().0.iter().filter(|e| e.action == "changed-outside").count();
        s.check_rules().unwrap();
        s.set("min_age", 0).unwrap();
        s.trust("npm", "@a/*").unwrap();
        s.set_rule("mirror x", "{}", "mirror", "x").unwrap();
        s.set_state("osv_checked", "5").unwrap();
        s.check_rules().unwrap();
        assert_eq!((told(), s.changed_outside().unwrap()), (0, None), "our own changes are fine");
        let outside = Connection::open(&path).unwrap();
        let changes = [
            "INSERT INTO trust VALUES('npm','@b/*')",
            "UPDATE setting SET value=5",
            "UPDATE state SET value='{1}' WHERE key='mirror x'",
            "INSERT INTO approval(eco) VALUES('npm')",
            "UPDATE audit SET detail='npm @c/*' WHERE id=2",
        ];
        for (n, sql) in changes.iter().enumerate() {
            outside.execute(sql, []).unwrap();
            s.check_rules().unwrap();
            s.check_rules().unwrap();
            assert_eq!(told(), n + 1, "told once: {sql}");
        }
        assert!(s.changed_outside().unwrap().is_some());
        outside.execute("DELETE FROM trust", []).unwrap();
        s.set("min_age", 7).unwrap();
        assert_eq!(told(), 6, "a change of our own does not cover one from outside");
    }

    #[test]
    fn rules_can_change_while_downloads_are_logged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let s = Store::open(&path).unwrap();
        thread::scope(|t| {
            let log = t.spawn(|| {
                let other = Connection::open(&path).unwrap();
                other.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
                for n in 0..400 {
                    other.execute("INSERT INTO event(at) VALUES(?)", [n]).unwrap();
                }
            });
            while !log.is_finished() {
                s.set("min_age", 7).unwrap();
                s.check_rules().unwrap();
            }
        });
    }

    #[test]
    fn one_answer_for_all_with_exceptions() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("g.db")).unwrap();
        let signed = || s.policy().signed.clone();
        assert!(signed().is_empty());
        s.set_for_all("signed", 1).unwrap();
        let can: Vec<_> = ALL.iter().filter(|e| e.signed_by().is_some()).map(|e| e.id()).collect();
        assert_eq!(signed(), can, "never one that has no signatures");
        assert!(can.contains(&"npm") && !can.contains(&"cargo"));
        s.set("signed:npm", 0).unwrap();
        assert!(!signed().iter().any(|e| e == "npm") && signed().len() == can.len() - 1);
        s.set_for_all("signed", 1).unwrap();
        assert!(signed().iter().any(|e| e == "npm"), "exceptions are gone");
        s.set_for_all("signed", 0).unwrap();
        s.set("signed:npm", 1).unwrap();
        assert_eq!(signed(), ["npm"]);
    }
}

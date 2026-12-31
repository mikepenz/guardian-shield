//! What the check before commits stopped, and what a person let through. Only fingerprints are kept, never a secret.

use super::{Store, lock, writing};
use aws_lc_rs::rand;
use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS commit_stopped(id TEXT PRIMARY KEY, anywhere TEXT, repository TEXT, file TEXT, line INTEGER, kind TEXT, hint TEXT, at INTEGER, note TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS commit_allowed(id TEXT PRIMARY KEY, everywhere INTEGER, repository TEXT, file TEXT, kind TEXT, hint TEXT, at INTEGER) WITHOUT ROWID;";

/// The setting: whether a commit may not add what does not pin one version.
pub const PINNED: &str = "require_pinned";
/// State: what the fingerprints are made with.
const SALT: &str = "commit_salt";
/// What was stopped is kept this long, and no more than this many.
const DAYS: i64 = 30;
const ROWS: i64 = 50;

/// Something that stopped a commit.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopped {
    /// The fingerprint of the secret in this file of this repository.
    pub id: String,
    /// The fingerprint of the secret wherever it is.
    pub anywhere: String,
    pub repository: String,
    pub file: String,
    pub line: i64,
    pub kind: String,
    /// The public start of a token and its end.
    pub hint: String,
    pub at: i64,
    /// Why an agent thinks it may pass. Written by the agent.
    pub note: String,
}

/// Something that a person let through.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Passed {
    pub id: String,
    pub everywhere: bool,
    pub repository: String,
    pub file: String,
    pub kind: String,
    pub hint: String,
    pub at: i64,
}

impl Store {
    /// On unless a person turned it off.
    pub fn requires_pinned(&self) -> Result<bool> {
        Ok(self.setting(PINNED)?.is_none_or(|v| v != 0))
    }

    /// Made once, so fingerprints mean nothing on another Mac.
    pub fn commit_salt(&self) -> Result<String> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        if let Some(salt) = tx.query_row("SELECT value FROM state WHERE key=?", [SALT], |r| r.get(0)).optional()? {
            return Ok(salt);
        }
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let salt: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        tx.execute("INSERT INTO state VALUES(?,?)", [SALT, &salt])?;
        tx.commit()?;
        Ok(salt)
    }

    /// Stopped again, it keeps what an agent wrote about it.
    pub fn note_stopped(&self, all: &[Stopped], now: i64) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        for s in all {
            tx.execute(
                "INSERT INTO commit_stopped(id,anywhere,repository,file,line,kind,hint,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT DO UPDATE SET line=?5, at=?8",
                params![s.id, s.anywhere, s.repository, s.file, s.line, s.kind, s.hint, now],
            )?;
        }
        tx.execute(
            "DELETE FROM commit_stopped WHERE at < ?1 OR id NOT IN (SELECT id FROM commit_stopped ORDER BY at DESC LIMIT ?2)",
            params![now - DAYS * crate::DAY, ROWS],
        )?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Adds an agent's reason to what was stopped, found by the start of its fingerprint.
    pub fn ask_stopped(&self, start: &str, note: &str) -> Result<bool> {
        let n = lock(&self.write).execute("UPDATE commit_stopped SET note=?2 WHERE substr(id, 1, length(?1)) = ?1", [start, note])?;
        self.tell();
        Ok(n > 0)
    }

    /// The newest first.
    pub fn stopped(&self, now: i64) -> Result<Vec<Stopped>> {
        self.query("SELECT id, anywhere, repository, file, line, kind, hint, at, note FROM commit_stopped WHERE at >= ? ORDER BY at DESC, file, line", [now - DAYS * crate::DAY], |r| {
            Ok(Stopped { id: r.get(0)?, anywhere: r.get(1)?, repository: r.get(2)?, file: r.get(3)?, line: r.get(4)?, kind: r.get(5)?, hint: r.get(6)?, at: r.get(7)?, note: r.get(8)? })
        })
    }

    pub fn dismiss_stopped(&self, id: &str) -> Result<()> {
        lock(&self.write).execute("DELETE FROM commit_stopped WHERE id=?", [id])?;
        self.tell();
        Ok(())
    }

    /// Lets what was stopped through from now on, in its file or everywhere.
    pub fn let_through(&self, id: &str, everywhere: bool, now: i64) -> Result<()> {
        let s = self.stopped(now)?.into_iter().find(|s| s.id == id).ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let whereabouts = if everywhere { "everywhere".to_owned() } else { format!("in {} of {}", s.file, s.repository) };
        self.change("allow-secret", &format!("{} {} {whereabouts}", s.kind, s.hint), |c| {
            let key = if everywhere { &s.anywhere } else { &s.id };
            c.execute(
                "INSERT OR REPLACE INTO commit_allowed VALUES(?,?,?,?,?,?,?)",
                params![key, everywhere, s.repository, s.file, s.kind, s.hint, now],
            )?;
            // What this covers does not wait for an answer any more.
            let covered = if everywhere { "DELETE FROM commit_stopped WHERE anywhere=?" } else { "DELETE FROM commit_stopped WHERE id=?" };
            c.execute(covered, [key]).map(drop)
        })
    }

    pub fn no_longer_let_through(&self, id: &str) -> Result<()> {
        let Some(p) = self.let_through_all()?.into_iter().find(|p| p.id == id) else { return Ok(()) };
        self.change("disallow-secret", &format!("{} {} in {}", p.kind, p.hint, p.file), |c| {
            c.execute("DELETE FROM commit_allowed WHERE id=?", [id]).map(drop)
        })
    }

    pub fn let_through_all(&self) -> Result<Vec<Passed>> {
        self.query("SELECT id, everywhere, repository, file, kind, hint, at FROM commit_allowed ORDER BY at DESC, id", [], |r| {
            Ok(Passed {
                id: r.get(0)?,
                everywhere: r.get(1)?,
                repository: r.get(2)?,
                file: r.get(3)?,
                kind: r.get(4)?,
                hint: r.get(5)?,
                at: r.get(6)?,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn stopped(id: &str, anywhere: &str) -> Stopped {
        Stopped {
            id: id.into(),
            anywhere: anywhere.into(),
            repository: "/r".into(),
            file: "a".into(),
            kind: "npm token".into(),
            ..Default::default()
        }
    }

    #[test]
    fn what_a_person_lets_through_is_a_rule() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let salt = store.commit_salt().unwrap();
        assert_eq!((salt.len(), store.commit_salt().unwrap()), (64, salt));
        store.note_stopped(&[stopped("aa11", "ff"), stopped("bb22", "ff"), stopped("cc33", "ee")], 1000).unwrap();
        assert!(store.ask_stopped("aa1", "a test value").unwrap() && !store.ask_stopped("zz", "x").unwrap());
        store.note_stopped(&[stopped("aa11", "ff")], 2000).unwrap();
        let first = store.stopped(2000).unwrap().remove(0);
        assert_eq!((first.id.as_str(), first.note.as_str(), first.at), ("aa11", "a test value", 2000));
        store.let_through("aa11", true, 2000).unwrap();
        assert_eq!(
            store.stopped(2000).unwrap().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["cc33"],
            "both places of it are covered"
        );
        store.let_through("cc33", false, 2000).unwrap();
        assert_eq!(
            store.let_through_all().unwrap().iter().map(|p| (p.id.as_str(), p.everywhere)).collect::<Vec<_>>(),
            [("cc33", false), ("ff", true)]
        );
        assert!(store.let_through("zz", false, 2000).is_err());
        store.check_rules().unwrap();
        assert_eq!(store.changed_outside().unwrap(), None);
        Connection::open(dir.path().join("a.db")).unwrap().execute("INSERT INTO commit_allowed VALUES('dd',1,'','','','',0)", []).unwrap();
        store.check_rules().unwrap();
        assert!(store.changed_outside().unwrap().is_some());
        store.no_longer_let_through("dd").unwrap();
        store.no_longer_let_through("ff").unwrap();
        assert_eq!(store.let_through_all().unwrap().len(), 1);
        assert_eq!(store.history(0).unwrap().1, None);
    }

    #[test]
    fn old_and_too_much_of_what_was_stopped_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let many: Vec<_> = (0..60).map(|i| stopped(&format!("{i:04}"), "x")).collect();
        store.note_stopped(&many, 1000).unwrap();
        assert_eq!(store.stopped(1000).unwrap().len(), 50);
        store.note_stopped(&[stopped("new", "y")], 1000 + 31 * crate::DAY).unwrap();
        assert_eq!(store.stopped(1000 + 31 * crate::DAY).unwrap().len(), 1);
    }
}

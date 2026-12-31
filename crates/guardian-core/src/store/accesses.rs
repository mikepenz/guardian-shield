//! Which programs opened files with secrets, while watching is on. One row for each program, file and kind of access,
//! however often it happens. Paths and program names only, never what a file holds.

use super::{Store, lock, writing};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::Serialize;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS access(id TEXT PRIMARY KEY, program TEXT, signer TEXT, parents TEXT, kind TEXT, file TEXT, wrote INTEGER,
 level INTEGER, why TEXT, score REAL, first INTEGER, last INTEGER, count INTEGER, alerted INTEGER,
 who TEXT NOT NULL DEFAULT '', proof INTEGER NOT NULL DEFAULT 0, refused TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS accepted(who TEXT, file TEXT, wrote INTEGER, program TEXT, at INTEGER, PRIMARY KEY(who, file, wrote)) WITHOUT ROWID;";

/// Newer than the first databases of the watch.
pub(super) fn migrate(c: &Connection) -> Result<()> {
    if c.prepare("SELECT who FROM access").is_err() {
        c.execute_batch(
            "ALTER TABLE access ADD COLUMN who TEXT NOT NULL DEFAULT ''; ALTER TABLE access ADD COLUMN proof INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    if c.prepare("SELECT refused FROM access").is_err() {
        c.execute_batch("ALTER TABLE access ADD COLUMN refused TEXT NOT NULL DEFAULT ''")?;
    }
    Ok(())
}

/// Rows are kept this long, and no more than this many. What is usual goes first.
const DAYS: i64 = 30;
const ROWS: i64 = 500;
/// The level from which a person is told.
pub const ALERT: i64 = 2;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Access {
    /// What makes it the same thing as before.
    pub id: String,
    pub program: String,
    /// `Apple`, the team that signed it, or empty.
    pub signer: String,
    /// What an acceptance would hold on to (`guardian_watch::accept`), empty if nothing.
    pub who: String,
    /// Why nothing could be accepted. Empty together with `who`: seen before this was noted.
    pub refused: String,
    /// 0: the signer is only what it says. 1: checked against Apple's certificate. 2: and no code can be put into it.
    pub proof: i64,
    /// The programs above it, the nearest first, joined.
    pub parents: String,
    /// The kind of secret.
    pub kind: String,
    pub file: String,
    pub wrote: bool,
    /// 0 is usual, 1 is not known, 2 is told to the person.
    pub level: i64,
    pub why: String,
    /// How likely the model finds it theft, if it was asked.
    pub score: Option<f64>,
    pub first: i64,
    pub last: i64,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Accepted {
    pub who: String,
    pub program: String,
    /// Empty: every file, for reading and writing.
    pub file: String,
    pub wrote: bool,
    pub at: i64,
}

impl Store {
    /// Adds what was seen, and says which of it was not there before.
    pub fn note_accesses(&self, all: &[Access], now: i64) -> Result<Vec<Access>> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let mut new = Vec::new();
        let mut louder = false;
        for a in all {
            let before: Option<i64> = tx.query_row("SELECT level FROM access WHERE id=?", [&a.id], |r| r.get(0)).optional()?;
            tx.execute(
                "INSERT INTO access VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,NULL,?10,?10,?11,IIF(?8>=?12,?10,NULL),?13,?14,?15)
                 ON CONFLICT DO UPDATE SET last=?10, count=count+?11, why=IIF(?8>level,?9,why), who=?13, proof=?14, refused=?15,
                   alerted=IIF(?8>=?12 AND level<?12,?10,alerted), level=MAX(level,?8)",
                params![
                    a.id,
                    a.program,
                    a.signer,
                    a.parents,
                    a.kind,
                    a.file,
                    a.wrote,
                    a.level,
                    a.why,
                    now,
                    a.count.max(1),
                    ALERT,
                    a.who,
                    a.proof,
                    a.refused
                ],
            )?;
            match before {
                None => new.push(a.clone()),
                Some(level) => louder |= a.level > level,
            }
        }
        if !new.is_empty() {
            tx.execute(
                "DELETE FROM access WHERE last < ?1 OR id NOT IN (SELECT id FROM access ORDER BY level DESC, last DESC LIMIT ?2)",
                params![now - DAYS * crate::DAY, ROWS],
            )?;
        }
        tx.commit()?;
        drop(c);
        // Counting on is no news. An install opens the same files hundreds of times.
        if louder || !new.is_empty() {
            self.tell();
        }
        Ok(new)
    }

    /// What a model says. It can raise a row to an alert, and never lowers one.
    pub fn score_access(&self, id: &str, score: f64, raise: bool, now: i64) -> Result<()> {
        lock(&self.write).execute(
            "UPDATE access SET score=?2, why=IIF(?3 AND level<?4,'the model finds it likely to be theft',why),
               alerted=IIF(?3 AND level<?4,?5,alerted), level=IIF(?3,MAX(level,?4),level) WHERE id=?1",
            params![id, score, raise, ALERT, now],
        )?;
        self.tell();
        Ok(())
    }

    /// What is not usual, the loudest and newest first.
    pub fn accesses(&self) -> Result<Vec<Access>> {
        self.query(
            "SELECT id, program, signer, parents, kind, file, wrote, level, why, score, first, last, count, who, proof, refused FROM access
             WHERE level > 0 ORDER BY level DESC, last DESC LIMIT 200",
            [],
            |r| {
                Ok(Access {
                    id: r.get(0)?,
                    program: r.get(1)?,
                    signer: r.get(2)?,
                    parents: r.get(3)?,
                    kind: r.get(4)?,
                    file: r.get(5)?,
                    wrote: r.get(6)?,
                    level: r.get(7)?,
                    why: r.get(8)?,
                    score: r.get(9)?,
                    first: r.get(10)?,
                    last: r.get(11)?,
                    count: r.get(12)?,
                    who: r.get(13)?,
                    proof: r.get(14)?,
                    refused: r.get(15)?,
                })
            },
        )
    }

    /// The kind of secret and the program of everything that became an alert since a moment.
    pub fn access_alerts(&self, since: i64) -> Result<Vec<(String, String)>> {
        self.query("SELECT kind, program FROM access WHERE alerted > ? ORDER BY alerted DESC", [since], |r| Ok((r.get(0)?, r.get(1)?)))
    }

    /// Applies what a person accepted: it counts as usual. A program that lies where an accepted one did and is another one
    /// is an alert, also one that nothing could be accepted of, such as a copy of a program of macOS put in its place.
    pub fn weigh_access(&self, a: &mut Access) -> Result<()> {
        let found: Option<bool> = lock(&self.write)
            .query_row(
                "SELECT MAX(who=?1) FROM accepted WHERE (file=?2 AND wrote=?3 OR file='') AND (who=?1 OR program=?4) HAVING COUNT(*) > 0",
                params![a.who, a.file, a.wrote, a.program],
                |r| r.get(0),
            )
            .optional()?;
        match found {
            Some(true) => a.level = 0,
            Some(false) => {
                a.level = ALERT;
                a.why = "this is not the program that you said was fine".into();
            }
            None => {}
        }
        Ok(())
    }

    /// A person says that this program may read this file. `program` and `file` are what they were asked about, so that
    /// nothing else is accepted than what was shown. False if there is no such row.
    pub fn accept_access(&self, id: &str, program: &str, file: &str, now: i64) -> Result<bool> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let added = tx.execute(
            "INSERT OR REPLACE INTO accepted SELECT who, file, wrote, program, ?4 FROM access
             WHERE id=?1 AND program=?2 AND file=?3 AND who<>''",
            params![id, program, file, now],
        )?;
        tx.execute("DELETE FROM access WHERE (who, file, wrote) IN (SELECT who, file, wrote FROM accepted)", [])?;
        if added > 0 {
            super::audit(&tx, "watch-accept", &format!("{program} may open {file}"))?;
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(added > 0)
    }

    /// A person says that this program may read and change every file with secrets. It holds on to what the program is, as
    /// shown in the row `id`, and takes the place of what was said before about it. False if there is no such row.
    pub fn approve_program(&self, id: &str, program: &str, now: i64) -> Result<bool> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let who: Option<String> =
            tx.query_row("SELECT who FROM access WHERE id=?1 AND program=?2 AND who<>''", [id, program], |r| r.get(0)).optional()?;
        let Some(who) = who else { return Ok(false) };
        tx.execute("DELETE FROM accepted WHERE who=?1 OR program=?2", params![who, program])?;
        tx.execute("INSERT INTO accepted VALUES(?1, '', 0, ?2, ?3)", params![who, program, now])?;
        tx.execute("DELETE FROM access WHERE who=?1", [&who])?;
        super::audit(&tx, "watch-accept", &format!("{program} may open and change every file with secrets"))?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(true)
    }

    pub fn accepted(&self) -> Result<Vec<Accepted>> {
        self.query("SELECT who, program, file, wrote, at FROM accepted ORDER BY at DESC, program, file", [], |r| {
            Ok(Accepted { who: r.get(0)?, program: r.get(1)?, file: r.get(2)?, wrote: r.get(3)?, at: r.get(4)? })
        })
    }

    pub fn forget_accepted(&self, who: &str, file: &str, wrote: bool) -> Result<()> {
        let c = lock(&self.write);
        if c.execute("DELETE FROM accepted WHERE who=?1 AND file=?2 AND wrote=?3", params![who, file, wrote])? > 0 {
            let what = if file.is_empty() { "a program" } else { file };
            super::audit(&c, "watch-forget", &format!("an acceptance for {what} was taken back"))?;
        }
        drop(c);
        self.tell();
        Ok(())
    }

    pub fn clear_accesses(&self) -> Result<()> {
        lock(&self.write).execute("DELETE FROM access", [])?;
        self.tell();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: &str, level: i64) -> Access {
        Access {
            id: id.into(),
            program: id.into(),
            kind: "AWS".into(),
            level,
            why: format!("level {level}"),
            count: 1,
            ..Default::default()
        }
    }

    #[test]
    fn an_accepted_program_is_quiet_and_another_in_its_place_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).unwrap();
        let mut a = Access { program: "/x/tool".into(), file: "~/.netrc".into(), who: "file:aa".into(), ..seen("a", 1) };
        store.note_accesses(std::slice::from_ref(&a), 100).unwrap();
        assert!(!store.accept_access("a", "/x/other", "~/.netrc", 110).unwrap(), "not what was shown");
        assert!(store.accept_access("a", "/x/tool", "~/.netrc", 110).unwrap());
        assert!(store.accesses().unwrap().is_empty());
        store.weigh_access(&mut a).unwrap();
        assert_eq!(a.level, 0);
        let mut replaced = Access { who: "file:bb".into(), level: 1, ..a.clone() };
        store.weigh_access(&mut replaced).unwrap();
        assert_eq!(replaced.level, ALERT);
        let mut writing = Access { wrote: true, level: 1, ..a.clone() };
        store.weigh_access(&mut writing).unwrap();
        assert_eq!(writing.level, 1, "reading was accepted, not writing");
        store.forget_accepted("file:aa", "~/.netrc", false).unwrap();
        assert!(store.accepted().unwrap().is_empty());
    }

    #[test]
    fn an_approved_program_is_quiet_everywhere_until_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).unwrap();
        let a = Access { program: "/x/tool".into(), file: "~/.netrc".into(), who: "file:aa".into(), ..seen("a", 1) };
        let other = Access { id: "b".into(), file: "~/.npmrc".into(), ..a.clone() };
        store.note_accesses(&[a.clone(), other.clone()], 100).unwrap();
        assert!(store.accept_access("a", "/x/tool", "~/.netrc", 105).unwrap());
        assert!(!store.approve_program("b", "/x/other", 110).unwrap(), "not what was shown");
        assert!(store.approve_program("b", "/x/tool", 110).unwrap());
        assert!(store.accesses().unwrap().is_empty());
        let all = store.accepted().unwrap();
        assert_eq!((all.len(), all[0].file.as_str()), (1, ""), "the word about one file is part of the word about all");

        let mut writing = Access { file: "~/.ssh/authorized_keys".into(), wrote: true, level: ALERT, ..a.clone() };
        store.weigh_access(&mut writing).unwrap();
        assert_eq!(writing.level, 0);
        // Another build, and something in its place that nothing can be accepted of.
        for who in ["file:bb", ""] {
            let mut replaced = Access { who: who.into(), file: "~/.aws/credentials".into(), level: 1, ..a.clone() };
            store.weigh_access(&mut replaced).unwrap();
            assert_eq!(replaced.level, ALERT, "{who}");
        }
        store.forget_accepted("file:aa", "", false).unwrap();
        let mut after = Access { level: 1, ..other };
        store.weigh_access(&mut after).unwrap();
        assert_eq!(after.level, 1);
    }

    #[test]
    fn counts_the_same_thing_and_alerts_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).unwrap();
        assert_eq!(store.note_accesses(&[seen("a", 1), seen("b", 0)], 100).unwrap().len(), 2);
        assert!(store.note_accesses(&[seen("a", 1)], 110).unwrap().is_empty());
        let all = store.accesses().unwrap();
        assert_eq!((all.len(), all[0].count, all[0].first, all[0].last), (1, 2, 100, 110), "the usual one is not listed");
        assert!(store.access_alerts(0).unwrap().is_empty());

        // A low score changes nothing but the score.
        store.score_access("a", 0.1, false, 120).unwrap();
        assert_eq!((store.accesses().unwrap()[0].level, store.accesses().unwrap()[0].score), (1, Some(0.1)));
        store.score_access("a", 0.9, true, 130).unwrap();
        assert_eq!(store.access_alerts(125).unwrap(), [("AWS".to_owned(), "a".to_owned())]);
        // Nothing lowers it, and it is not told again.
        store.score_access("a", 0.0, false, 140).unwrap();
        store.note_accesses(&[seen("a", 1)], 150).unwrap();
        assert_eq!(store.accesses().unwrap()[0].level, ALERT);
        assert!(store.access_alerts(135).unwrap().is_empty());

        store.clear_accesses().unwrap();
        assert!(store.accesses().unwrap().is_empty());
    }
}

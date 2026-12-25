//! Repositories other than the public ones, that the tools and projects of a person use.

use super::{Store, lock, writing};
use guardian_registry::Address;
use rusqlite::{Connection, OptionalExtension, Result, params};
use std::collections::HashSet;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS repository(id INTEGER PRIMARY KEY, eco TEXT, address TEXT, state TEXT NOT NULL DEFAULT '', wait INTEGER NOT NULL DEFAULT 1, UNIQUE(eco, address));
CREATE TABLE IF NOT EXISTS repository_use(repository INTEGER, place TEXT, PRIMARY KEY(repository, place)) WITHOUT ROWID;";

/// What a person decided about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    None,
    /// Its downloads are checked like those of the public ones.
    Covered,
    /// It may be used without encryption.
    Allowed,
}

impl Decision {
    pub fn id(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Covered => "covered",
            Self::Allowed => "allowed",
        }
    }
    fn read(id: &str) -> Self {
        [Self::Covered, Self::Allowed].into_iter().find(|d| d.id() == id).unwrap_or(Self::None)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Repository {
    pub id: i64,
    pub ecosystem: String,
    pub address: Address,
    pub decision: Decision,
    /// Whether new versions have to wait here too.
    pub waits: bool,
    /// Projects and settings files that name it. Empty if none does anymore.
    pub places: Vec<String>,
}

impl Store {
    pub fn repositories(&self) -> Result<Vec<Repository>> {
        let mut all = self.query("SELECT id, eco, address, state, wait FROM repository ORDER BY eco, address", [], |r| {
            let (id, ecosystem, address, state, waits) = (r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get(4)?);
            Ok(Address::parse(&address).map(|address| Repository {
                id,
                ecosystem,
                address,
                decision: Decision::read(&state),
                waits,
                places: Vec::new(),
            }))
        })?;
        for r in all.iter_mut().flatten() {
            r.places = self.query("SELECT place FROM repository_use WHERE repository=? ORDER BY place", [r.id], |r| r.get(0))?;
        }
        Ok(all.into_iter().flatten().collect())
    }

    /// Everything the last search found. What nobody decided about and nothing uses anymore is forgotten.
    /// Returns whether something changed.
    pub fn found_repositories(&self, found: &[(String, Address, Vec<String>)]) -> Result<bool> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let uses = |c: &Connection| -> Result<HashSet<(i64, String)>> {
            c.prepare("SELECT repository, place FROM repository_use")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
        };
        let before = uses(&tx)?;
        let mut now = HashSet::new();
        for (eco, address, places) in found {
            let address = address.to_string();
            tx.execute("INSERT OR IGNORE INTO repository(eco, address) VALUES(?,?)", [eco, &address])?;
            let id: i64 = tx.query_row("SELECT id FROM repository WHERE eco=? AND address=?", [eco, &address], |r| r.get(0))?;
            now.extend(places.iter().map(|p| (id, p.clone())));
        }
        if now == before {
            return Ok(false);
        }
        tx.execute("DELETE FROM repository_use", [])?;
        for (id, place) in &now {
            tx.execute("INSERT INTO repository_use VALUES(?,?)", params![id, place])?;
        }
        tx.execute("DELETE FROM repository WHERE state='' AND id NOT IN (SELECT repository FROM repository_use)", [])?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(true)
    }

    pub fn decide_repository(&self, id: i64, decision: Decision) -> Result<()> {
        let action = if decision == Decision::None { "repository-reset" } else { "repository" };
        let detail = match decision {
            Decision::None => format!("{}: no longer an exception, and not checked", self.shown(id)?),
            Decision::Covered => format!("{}: its downloads are checked", self.shown(id)?),
            Decision::Allowed => format!("{}: allowed without encryption", self.shown(id)?),
        };
        self.change(action, &detail, |c| c.execute("UPDATE repository SET state=? WHERE id=?", params![decision.id(), id]).map(drop))
    }

    pub fn repository_waits(&self, id: i64, waits: bool) -> Result<()> {
        let detail = format!("{}: new versions {}", self.shown(id)?, if waits { "wait" } else { "do not wait" });
        self.change("repository", &detail, |c| c.execute("UPDATE repository SET wait=? WHERE id=?", params![waits, id]).map(drop))
    }

    /// For the history. Without parts of the address that look like a token.
    fn shown(&self, id: i64) -> Result<String> {
        let address: Option<String> =
            lock(&self.read).query_row("SELECT address FROM repository WHERE id=?", [id], |r| r.get(0)).optional()?;
        address.and_then(|a| Address::parse(&a)).map(|a| a.shown()).ok_or(rusqlite::Error::QueryReturnedNoRows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_outlive_the_search_and_the_rest_goes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let found = |list: &[(&str, &[&str])]| -> Vec<_> {
            list.iter().map(|(a, p)| ("npm".to_owned(), Address::parse(a).unwrap(), p.iter().map(|p| (*p).to_owned()).collect())).collect()
        };
        assert!(store.found_repositories(&found(&[("https://a.test/npm", &["/p", "/q"]), ("http://b.test/", &["/p"])])).unwrap());
        assert!(
            !store.found_repositories(&found(&[("http://b.test/", &["/p"]), ("https://a.test/npm/", &["/q", "/p"])])).unwrap(),
            "nothing new"
        );
        let all = store.repositories().unwrap();
        assert_eq!(
            all.iter().map(|r| (r.address.to_string(), r.places.len(), r.waits)).collect::<Vec<_>>(),
            [("http://b.test/".into(), 1, true), ("https://a.test/npm/".into(), 2, true)]
        );
        let epoch = store.epoch();
        store.decide_repository(all[0].id, Decision::Allowed).unwrap();
        store.repository_waits(all[0].id, false).unwrap();
        assert!(store.epoch() > epoch, "earlier decisions no longer hold");
        assert!(store.found_repositories(&[]).unwrap());
        let left = store.repositories().unwrap();
        assert_eq!((left.len(), left[0].decision, left[0].waits, left[0].places.len()), (1, Decision::Allowed, false, 0));
        assert!(store.decide_repository(99, Decision::Covered).is_err());
        assert_eq!(store.history(0).unwrap().1, None);
        store.check_rules().unwrap();
        assert_eq!(store.changed_outside().unwrap(), None);
        Connection::open(dir.path().join("a.db")).unwrap().execute("UPDATE repository SET wait=1", []).unwrap();
        store.check_rules().unwrap();
        assert!(store.changed_outside().unwrap().is_some(), "a decision is a rule");
    }
}

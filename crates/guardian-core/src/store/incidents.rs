//! That malware may be on this Mac, from when something said so until a person closes it. Only what said so is kept:
//! names and versions of packages, and the names of known traces. No path and no secret.

use super::{Alert, Store, audit, lock, writing};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS incident(id INTEGER PRIMARY KEY, opened INTEGER NOT NULL, closed INTEGER);
CREATE TABLE IF NOT EXISTS incident_cause(incident INTEGER NOT NULL, cause TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(incident, cause)) WITHOUT ROWID;";

/// More would tell nothing new.
const CAUSES: i64 = 200;

/// What said that malware may be here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Cause {
    /// A package that turned out to be malware.
    Package { ecosystem: String, package: String, version: String, advisory: String },
    /// A known trace of malware, by the name of its indicator.
    Trace { trace: String },
    /// The person says that they ran something bad.
    Said,
}

impl From<&Alert> for Cause {
    fn from(a: &Alert) -> Self {
        Cause::Package { ecosystem: a.eco.clone(), package: a.package.clone(), version: a.version.clone(), advisory: a.advisory.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Incident {
    pub id: i64,
    pub opened: i64,
    /// What was told first, first.
    pub causes: Vec<Cause>,
}

/// Adds to the open incident, or opens one.
pub(super) fn add(c: &Connection, causes: &[Cause], now: i64) -> Result<()> {
    if causes.is_empty() {
        return Ok(());
    }
    let open: Option<i64> = c.query_row("SELECT id FROM incident WHERE closed IS NULL", [], |r| r.get(0)).optional()?;
    let id = match open {
        Some(id) => id,
        None => {
            c.execute("INSERT INTO incident(opened) VALUES(?)", [now])?;
            let id = c.last_insert_rowid();
            audit(c, "incident-opened", "malware may be on this Mac")?;
            id
        }
    };
    for cause in causes {
        let text = serde_json::to_string(cause).unwrap_or_default();
        c.execute(
            "INSERT OR IGNORE INTO incident_cause SELECT ?1, ?2, ?3 WHERE (SELECT COUNT(*) FROM incident_cause WHERE incident = ?1) < ?4",
            params![id, text, now, CAUSES],
        )?;
    }
    Ok(())
}

impl Store {
    /// The incident that nobody has closed yet.
    pub fn incident(&self) -> Result<Option<Incident>> {
        let open = self.query("SELECT id, opened FROM incident WHERE closed IS NULL", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let Some((id, opened)) = open.into_iter().next() else { return Ok(None) };
        let causes =
            self.query("SELECT cause FROM incident_cause WHERE incident = ? ORDER BY at, cause", [id], |r| r.get::<_, String>(0))?;
        Ok(Some(Incident { id, opened, causes: causes.iter().filter_map(|c| serde_json::from_str(c).ok()).collect() }))
    }

    /// Adds to the open incident, or opens one.
    pub fn open_incident(&self, causes: &[Cause], now: i64) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        add(&tx, causes, now)?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// A person is done with it. False if it was not open.
    pub fn close_incident(&self, id: i64, now: i64) -> Result<bool> {
        let closed = lock(&self.write).execute("UPDATE incident SET closed = ?2 WHERE id = ?1 AND closed IS NULL", [id, now])? > 0;
        if closed {
            self.audit("incident-closed", "malware may be on this Mac")?;
            self.tell();
        }
        Ok(closed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str) -> Cause {
        Cause::Package { ecosystem: "npm".into(), package: name.into(), version: "1.0.0".into(), advisory: "MAL-1".into() }
    }

    #[test]
    fn one_incident_is_open_until_it_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("db")).unwrap();
        assert_eq!(s.incident().unwrap(), None);
        s.open_incident(&[], 5).unwrap();
        assert_eq!(s.incident().unwrap(), None, "nothing said so");
        s.open_incident(&[package("a")], 10).unwrap();
        s.open_incident(&[package("a"), Cause::Trace { trace: "t".into() }, Cause::Said], 20).unwrap();
        let open = s.incident().unwrap().unwrap();
        assert_eq!((open.opened, open.causes.len(), &open.causes[0]), (10, 3, &package("a")));
        assert!(!s.close_incident(open.id + 1, 30).unwrap());
        assert!(s.close_incident(open.id, 30).unwrap());
        assert!(!s.close_incident(open.id, 40).unwrap());
        assert_eq!(s.incident().unwrap(), None);
        s.open_incident(&[package("b")], 50).unwrap();
        let next = s.incident().unwrap().unwrap();
        assert!(next.id != open.id && next.causes == [package("b")]);
        let many: Vec<_> = (0..300).map(|i| package(&format!("p{i}"))).collect();
        s.open_incident(&many, 60).unwrap();
        assert_eq!(s.incident().unwrap().unwrap().causes.len(), CAUSES as usize);
    }
}

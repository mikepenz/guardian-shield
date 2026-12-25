//! What versions stood for when this Mac first saw them, such as the commit of their tag, to notice one that was moved to
//! other code. It is learned from lockfiles alone, so it cannot tell which side is the right one.

use super::{Store, audit, lock, writing};
use guardian_registry::Ecosystem;
use rusqlite::{Result, params};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS stamp(eco TEXT, package TEXT, version TEXT, stands_for TEXT, project TEXT, seen INTEGER, dated INTEGER, PRIMARY KEY(eco, package, version, stands_for, project)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS stamp_fine(eco TEXT, package TEXT, version TEXT, stands_for TEXT, reason TEXT, at INTEGER, PRIMARY KEY(eco, package, version, stands_for)) WITHOUT ROWID;";

/// Commits of one version that are shown, more than a person would look at. Anyone can write a lockfile.
const MOST: usize = 8;

/// One line of a lockfile.
#[derive(Debug, Clone, Deserialize)]
pub struct Stamped {
    pub project: String,
    pub package: String,
    pub version: String,
    pub stands_for: String,
    /// When the lockfile was last changed.
    pub at: i64,
}

/// A version that stands for more than one thing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Moved {
    pub ecosystem: String,
    pub package: String,
    pub version: String,
    /// The one that was seen first, then the others.
    pub sights: Vec<Sight>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sight {
    pub stands_for: String,
    /// When this Mac first saw it.
    pub seen: i64,
    /// Where it was seen. A project that is gone is not named.
    pub projects: Vec<String>,
    /// Why a person said that it is fine.
    pub fine: Option<String>,
}

impl Moved {
    /// Whether it waits for a person. What was seen first needs no word.
    pub fn open(&self) -> bool {
        self.sights.iter().skip(1).any(|s| s.fine.is_none())
    }
}

impl Store {
    pub fn remember_stamps(&self, eco: &dyn Ecosystem, found: &[Stamped], now: i64) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        {
            let mut insert =
                tx.prepare_cached("INSERT INTO stamp VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT DO UPDATE SET dated=MIN(dated, ?7)")?;
            for s in found {
                insert.execute(params![eco.id(), s.package, s.version, s.stands_for, s.project, now, s.at.min(now)])?;
            }
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Every version that stands for more than one thing, or only those of one package and version.
    pub fn moved(&self, of: Option<(&str, &str, &str)>) -> Result<Vec<Moved>> {
        let (eco, package, version) = of.map_or((None, None, None), |(e, p, v)| (Some(e), Some(p), Some(v)));
        let rows = self.query(
            "SELECT s.eco, s.package, s.version, s.stands_for, MIN(s.seen), json_group_array(s.project) FILTER (WHERE s.project != ''), f.reason
             FROM stamp s LEFT JOIN stamp_fine f USING(eco, package, version, stands_for)
             WHERE (s.eco, s.package, s.version) IN (SELECT eco, package, version FROM stamp WHERE ?1 IS NULL OR (eco=?1 AND package=?2 AND version=?3) GROUP BY 1,2,3 HAVING MIN(stands_for) != MAX(stands_for))
             GROUP BY 1,2,3,4 ORDER BY 1,2,3, MIN(s.seen), MIN(s.dated), 4",
            params![eco, package, version],
            |r| {
                let projects: Vec<String> = serde_json::from_str(r.get_ref(5)?.as_str()?).unwrap_or_default();
                let sight = Sight { stands_for: r.get(3)?, seen: r.get(4)?, projects, fine: r.get(6)? };
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, sight))
            },
        )?;
        let mut all: Vec<Moved> = Vec::new();
        for (ecosystem, package, version, sight) in rows {
            match all.last_mut().filter(|m| m.ecosystem == ecosystem && m.package == package && m.version == version) {
                Some(m) => m.sights.push(sight),
                None => all.push(Moved { ecosystem, package, version, sights: vec![sight] }),
            }
        }
        // Those that wait for a person are never cut off by ones that do not.
        for m in &mut all {
            m.sights[1..].sort_by_key(|s| s.fine.is_some());
            m.sights.truncate(MOST);
        }
        Ok(all)
    }

    /// A person says that these are fine, with a reason. Without one, the version is warned about again.
    pub fn moved_fine(
        &self,
        eco: &dyn Ecosystem,
        package: &str,
        version: &str,
        stands_for: &[String],
        reason: Option<&str>,
        now: i64,
    ) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let about = format!("{package} {version}");
        if let Some(reason) = reason {
            for s in stands_for {
                let known = tx.execute(
                    "INSERT OR REPLACE INTO stamp_fine SELECT ?1,?2,?3,?4,?5,?6 WHERE EXISTS(SELECT 1 FROM stamp WHERE eco=?1 AND package=?2 AND version=?3 AND stands_for=?4)",
                    params![eco.id(), package, version, s, reason, now],
                )?;
                if known > 0 {
                    audit(&tx, "moved-fine", &format!("{about} as {s}: {reason}"))?;
                }
            }
        } else if tx.execute("DELETE FROM stamp_fine WHERE eco=? AND package=? AND version=?", [eco.id(), package, version])? > 0 {
            audit(&tx, "moved-again", &about)?;
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::by_id;

    fn found(project: &str, stands_for: &str, at: i64) -> Stamped {
        Stamped { project: project.into(), package: "github.com/x/a".into(), version: "1.0.0".into(), stands_for: stands_for.into(), at }
    }

    #[test]
    fn a_version_that_stands_for_something_else_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let swift = by_id("swift").unwrap();
        let sights = |m: &[Moved]| {
            m[0].sights.iter().map(|s| (s.stands_for.clone(), s.seen, s.projects.len(), s.fine.is_some())).collect::<Vec<_>>()
        };
        store.remember_stamps(swift, &[found("/a", "old", 5), found("/b", "old", 6)], 100).unwrap();
        assert!(store.moved(None).unwrap().is_empty(), "the same everywhere");

        // Seen later, whatever the age of its file.
        store.remember_stamps(swift, &[found("/a", "new", 1)], 200).unwrap();
        let moved = store.moved(None).unwrap();
        assert!(moved[0].open());
        assert_eq!(sights(&moved), [("old".into(), 100, 2, false), ("new".into(), 200, 1, false)]);

        let fine = |what: &str, reason| store.moved_fine(swift, "github.com/x/a", "1.0.0", &[what.into()], reason, 300).unwrap();
        fine("never-seen", Some("x"));
        assert!(store.moved(None).unwrap()[0].open());
        fine("new", Some("They said so"));
        assert!(!store.moved(None).unwrap()[0].open());
        assert_eq!(store.history(0).unwrap().0.iter().filter(|e| e.action == "moved-fine").count(), 1);

        // A third one is news again.
        store.remember_stamps(swift, &[found("/c", "third", 1)], 400).unwrap();
        assert!(store.moved(None).unwrap()[0].open());
        fine("", None);
        assert!(store.moved(Some(("swift", "github.com/x/a", "1.0.0"))).unwrap()[0].sights.iter().all(|s| s.fine.is_none()));
        assert!(store.moved(Some(("swift", "github.com/x/a", "2.0.0"))).unwrap().is_empty());

        // What a deleted project had is remembered without its name.
        store.forget_project("/a").unwrap();
        assert_eq!(sights(&store.moved(None).unwrap())[0], ("old".into(), 100, 1, false));
    }

    #[test]
    fn many_accepted_commits_do_not_hide_a_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let swift = by_id("swift").unwrap();
        for i in 0..MOST as i64 + 2 {
            store.remember_stamps(swift, &[found("/a", &format!("c{i}"), 1)], 100 + i).unwrap();
            store.moved_fine(swift, "github.com/x/a", "1.0.0", &[format!("c{i}")], Some("ok"), 200).unwrap();
        }
        assert!(!store.moved(None).unwrap()[0].open());
        store.remember_stamps(swift, &[found("/a", "new", 1)], 300).unwrap();
        let m = store.moved(None).unwrap().remove(0);
        assert!(m.open() && m.sights.len() == MOST);
        assert_eq!((m.sights[0].stands_for.as_str(), m.sights[1].stands_for.as_str()), ("c0", "new"));
    }

    #[test]
    fn at_the_first_look_the_older_file_counts_as_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        store.remember_stamps(by_id("swift").unwrap(), &[found("/a", "b-newer", 9), found("/b", "z-older", 3)], 100).unwrap();
        assert_eq!(store.moved(None).unwrap()[0].sights[0].stands_for, "z-older");
    }
}

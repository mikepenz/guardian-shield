//! Approvals of single versions. One that was given because the version was too new is not needed for longer than that.

use super::{Store, notice_rules, remember_rules, writing};
use crate::{
    Verdict,
    policy::{Approval, Date, Policy},
};
use guardian_registry::by_id;
use rusqlite::{Connection, Result, params};

/// When a version (?1, ?2, ?3) that waits only for its age was published. Nothing if it waits for its signature.
const PUBLISHED: &str = "SELECT MAX(published) FROM held WHERE eco=?1 AND package=?2 AND version=?3 HAVING MAX(why) = ''";

/// How long an approval for one download lasts if nothing is downloaded.
const ONCE_UNUSED: i64 = 3600;
/// And how long after the first file of the version came through. One install can ask for several of its files.
const ONCE_AFTER: i64 = 600;

/// Adds what is newer than the database.
pub(super) fn migrate(c: &Connection) -> Result<()> {
    if c.prepare("SELECT once FROM approval").is_err() {
        add_published(c)?;
        // The checksum over the rules does not cover it: it can only make an approval end sooner.
        c.execute_batch("ALTER TABLE approval ADD COLUMN once INTEGER NOT NULL DEFAULT 0")?;
    }
    Ok(())
}

/// Adds the date to a database from before, also to the approvals that are there.
fn add_published(c: &Connection) -> Result<()> {
    if c.prepare("SELECT published FROM approval").is_ok() {
        return Ok(());
    }
    let tx = writing(c)?;
    tx.execute_batch("ALTER TABLE approval ADD COLUMN published INTEGER")?;
    // Before our own change covers it.
    notice_rules(&tx)?;
    let filled = PUBLISHED.replace("?1", "approval.eco").replace("?2", "approval.package").replace("?3", "approval.version");
    tx.execute(&format!("UPDATE approval SET published=({filled})"), [])?;
    remember_rules(&tx)?;
    tx.commit()
}

impl Store {
    /// Allows exactly this version. If it waits for its age, only until it is old enough: see [`Self::drop_outgrown`].
    pub fn approve_version(&self, eco: &str, package: &str, version: &str, now: i64) -> Result<()> {
        self.flush();
        let published = self.query(PUBLISHED, [eco, package, version], |r| r.get::<_, Option<i64>>(0))?.pop().flatten();
        let min_age = self.policy().min_age;
        // One that is old enough was refused for something else.
        let published = published.filter(|p| p + min_age > now);
        self.approve(&Approval {
            eco: Some(eco.into()),
            package: Some(package.into()),
            version: Some(version.into()),
            expires: None,
            published,
        })
    }

    /// Allows exactly this version for one download: it ends shortly after the first file came through, and by itself after
    /// an hour without one. Nothing stays behind that would allow it again.
    pub fn approve_once(&self, eco: &str, package: &str, version: &str, now: i64) -> Result<()> {
        let approval = Approval {
            eco: Some(eco.into()),
            package: Some(package.into()),
            version: Some(version.into()),
            expires: Some(now + ONCE_UNUSED),
            published: None,
        };
        self.add_approval(&approval, true)
    }

    /// The ids of the approvals that are for one download.
    pub fn once(&self) -> Result<Vec<i64>> {
        self.query("SELECT id FROM approval WHERE once != 0", [], |r| r.get(0))
    }

    /// A file of this version came through. An approval for one download ends soon after that.
    pub(super) fn spend_once(&self, eco: &str, package: &str, version: &str, now: i64) -> Result<()> {
        // Hardly any download has an approval of its own, which is known without a look into the database.
        if !self.policy().is_approved(eco, package, version, now) {
            return Ok(());
        }
        let until = now + ONCE_AFTER;
        let unused = self.query(
            "SELECT id FROM approval WHERE once != 0 AND eco=?1 AND package=?2 AND version=?3 AND expires > ?4",
            params![eco, package, version, until],
            |r| r.get::<_, i64>(0),
        )?;
        for id in unused {
            self.change("used-once", &format!("{eco} {package} {version}"), |c| {
                c.execute("UPDATE approval SET expires=? WHERE id=?", [until, id]).map(drop)
            })?;
        }
        Ok(())
    }

    /// Removes the approvals of versions that would come through without them by now. One stays if something else, such
    /// as a missing signature, would then stop the version.
    pub fn drop_outgrown(&self, now: i64) -> Result<()> {
        let policy = self.policy();
        // Without a wait nothing is old enough. The wait can come back.
        if policy.off
            || policy.min_age == 0
            || !policy.approvals.iter().any(|a| a.old_enough_at(policy.min_age).is_some_and(|at| at <= now))
        {
            return Ok(());
        }
        let without = Policy { approvals: Vec::new(), ..(*policy).clone() };
        for (id, a) in self.approvals(now)? {
            let (Some(published), Some(package), Some(version)) = (a.published, &a.package, &a.version) else { continue };
            let Some(eco) = a.eco.as_deref().and_then(by_id) else { continue };
            if published + policy.min_age > now || without.needs_signature(eco.id(), package, version, now) {
                continue;
            }
            let known = self.advisories(eco, package)?;
            if !matches!(without.evaluate(eco, package, version, Date::At(published), &known, now), Verdict::Block(_)) {
                self.change("outgrown", &format!("{} {package} {version}", eco.id()), |c| {
                    c.execute("DELETE FROM approval WHERE id=?", [id]).map(drop)
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::lock, *};
    use crate::{
        DAY, advisory,
        store::{Event, tests::temp},
    };

    const NOW: i64 = 1_800_000_000;

    fn blocked(s: &Store, package: &str, result: &'static str, published: Option<i64>) {
        s.record(Event { at: NOW, eco: "npm", package: package.into(), version: "1.0.0".into(), result, published, ..Default::default() });
    }
    fn left(s: &Store, now: i64) -> Vec<String> {
        s.drop_outgrown(now).unwrap();
        s.approvals(now).unwrap().into_iter().filter_map(|(_, a)| a.package).collect()
    }

    #[test]
    fn an_approval_ends_when_the_version_is_old_enough() {
        let (_dir, s) = temp();
        blocked(&s, "new", "too-new", Some(NOW - DAY));
        blocked(&s, "old", "vulnerable", None);
        blocked(&s, "unsigned", "unsigned", None);
        for p in ["new", "old", "unsigned"] {
            s.approve_version("npm", p, "1.0.0", NOW).unwrap();
        }
        assert_eq!(left(&s, NOW + 6 * DAY - 1).len(), 3);
        assert_eq!(left(&s, NOW + 6 * DAY), ["unsigned", "old"], "only the one that waited for its age");
        let (history, broken) = s.history(0).unwrap();
        assert_eq!((history[0].action.as_str(), history[0].detail.as_str(), broken), ("outgrown", "npm new 1.0.0", None));
    }

    #[test]
    fn an_approval_for_one_download_ends_after_it() {
        let (_dir, s) = temp();
        let now = NOW;
        s.approve_once("npm", "a", "1.0.0", now).unwrap();
        let allowed = |at| s.policy().is_approved("npm", "a", "1.0.0", at);
        assert!(allowed(now + 3599) && !allowed(now + 3600), "by itself after an hour");
        assert_eq!(s.once().unwrap().len(), 1);
        // Another version, and a refusal, do not use it up.
        for (version, result) in [("1.1.0", "ok"), ("1.0.0", "too-new")] {
            s.record(Event { at: now + 60, eco: "npm", package: "a".into(), version: version.into(), result, ..Default::default() });
        }
        assert!(allowed(now + 3599));
        let used =
            |at| s.record(Event { at, eco: "npm", package: "a".into(), version: "1.0.0".into(), result: "ok", ..Default::default() });
        used(now + 60);
        assert!(allowed(now + 659) && !allowed(now + 660));
        // More files of the same install do not make it longer.
        used(now + 500);
        assert!(!allowed(now + 660));
        s.check_rules().unwrap();
        assert_eq!(s.changed_outside().unwrap(), None, "that was our own change");
    }

    #[test]
    fn an_approval_without_a_limit_is_not_used_up() {
        let (_dir, s) = temp();
        s.approve_version("npm", "a", "1.0.0", NOW).unwrap();
        s.record(Event { at: NOW, eco: "npm", package: "a".into(), version: "1.0.0".into(), result: "ok", ..Default::default() });
        assert!(s.policy().is_approved("npm", "a", "1.0.0", NOW + 365 * DAY));
    }

    #[test]
    fn it_stays_while_something_else_would_stop_the_version() {
        let (_dir, s) = temp();
        blocked(&s, "a", "too-new", Some(NOW - DAY));
        s.approve_version("npm", "a", "1.0.0", NOW).unwrap();
        let later = NOW + 30 * DAY;
        s.set("signed:npm", 1).unwrap();
        assert_eq!(left(&s, later), ["a"], "it may have no signature");
        s.set("signed:npm", 0).unwrap();
        s.set("block_critical", 1).unwrap();
        let bad = r#"{"id":"GHSA-1","database_specific":{"severity":"CRITICAL"},"affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.0"]}]}"#;
        s.update_advisories(&[advisory::parse(bad.as_bytes()).unwrap()]).unwrap();
        assert_eq!(left(&s, later), ["a"], "a critical problem");
        s.set("block_critical", 0).unwrap();
        s.set("min_age", 0).unwrap();
        assert_eq!(left(&s, later), ["a"], "the wait can come back");
        s.set("min_age", 60 * DAY).unwrap();
        assert_eq!(left(&s, later), ["a"], "it waits longer now");
        s.set("min_age", 7 * DAY).unwrap();
        assert!(left(&s, later).is_empty());
    }

    #[test]
    fn approvals_from_before_get_their_date() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let s = Store::open(&path).unwrap();
        blocked(&s, "a", "too-new", Some(NOW - DAY));
        s.flush();
        for p in ["a", "b"] {
            s.approve(&Approval { eco: Some("npm".into()), package: Some(p.into()), version: Some("1.0.0".into()), ..Default::default() })
                .unwrap();
        }
        lock(&s.write).execute_batch("ALTER TABLE approval DROP COLUMN published; ALTER TABLE approval DROP COLUMN once").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.approvals(NOW).unwrap().into_iter().map(|(_, a)| a.published).collect::<Vec<_>>(), [None, Some(NOW - DAY)]);
        s.check_rules().unwrap();
        assert_eq!(s.changed_outside().unwrap(), None, "that was our own change");
    }
}

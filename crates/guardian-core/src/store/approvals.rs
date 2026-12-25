//! Approvals of single versions. One that was given because the version was too new is not needed for longer than that.

use super::{Store, notice_rules, remember_rules, writing};
use crate::{
    Verdict,
    policy::{Approval, Date, Policy},
};
use guardian_registry::by_id;
use rusqlite::{Connection, Result};

/// When a version (?1, ?2, ?3) that waits only for its age was published. Nothing if it waits for its signature.
const PUBLISHED: &str = "SELECT MAX(published) FROM held WHERE eco=?1 AND package=?2 AND version=?3 HAVING MAX(why) = ''";

/// Adds the date to a database from before, also to the approvals that are there.
pub(super) fn migrate(c: &Connection) -> Result<()> {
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
        lock(&s.write).execute_batch("ALTER TABLE approval DROP COLUMN published").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.approvals(NOW).unwrap().into_iter().map(|(_, a)| a.published).collect::<Vec<_>>(), [None, Some(NOW - DAY)]);
        s.check_rules().unwrap();
        assert_eq!(s.changed_outside().unwrap(), None, "that was our own change");
    }
}

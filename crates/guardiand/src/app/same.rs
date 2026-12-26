//! The figures of the statistics did not change when they were made faster: the first version of the code is kept
//! here, and both have to give the same answer for every period.

use super::*;
use guardian_core::store::Event;

mod before {
    use super::super::*;

    pub(super) fn statistics(store: &Store, days: i64, now: i64) -> Result<Value, Error> {
        store.flush();
        let since = now - days * DAY;
        // A year is shown by month.
        let (form, step) = if days > 90 { ("%Y-%m", "month") } else { ("%Y-%m-%d", "day") };
        let series = store.query(
            "SELECT strftime(?2, at, 'unixepoch', 'localtime'), eco, CASE WHEN result IN ('ok','warn') THEN 'checked' WHEN result IN ('too-new','unknown-date','unsigned','other-signer') THEN 'waited' ELSE 'blocked' END, COUNT(*), SUM(bytes)
             FROM event WHERE at > ?1 AND result != 'untrusted' GROUP BY 1, 2, 3 ORDER BY 1",
            (since, form),
            |r| Ok(json!({ "at": r.get::<_, String>(0)?, "ecosystem": r.get::<_, String>(1)?, "kind": r.get::<_, String>(2)?, "n": r.get::<_, i64>(3)?, "bytes": r.get::<_, i64>(4)? })),
        )?;
        let count = |sql: &str| -> Result<HashMap<String, i64>, Error> {
            Ok(store.query(sql, [since], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect())
        };
        let checked = count("SELECT eco, COUNT(*) FROM event WHERE at > ?1 AND result IN ('ok','warn') GROUP BY 1")?;
        let first = count(
            "SELECT eco, COUNT(*) FROM (SELECT eco FROM used GROUP BY eco, package, version HAVING MIN(first) > ?1 AND MAX(count) > 0) GROUP BY 1",
        )?;
        let held = count("SELECT eco, COUNT(*) FROM (SELECT DISTINCT eco, package, version FROM held WHERE first > ?1) GROUP BY 1")?;
        let malware = count(
            "SELECT eco, COUNT(*) FROM (SELECT DISTINCT eco, package, version FROM event WHERE at > ?1 AND result = 'malware') GROUP BY 1",
        )?;
        let bytes = count("SELECT eco, SUM(bytes) FROM event WHERE at > ?1 AND result IN ('ok','warn') GROUP BY 1")?;
        let mut problems: HashMap<&str, std::collections::HashSet<(String, String)>> = HashMap::new();
        for f in findings(store, None)? {
            problems.entry(f.ecosystem).or_default().insert((f.package, f.version));
        }
        let of = |m: &HashMap<String, i64>, id: &str| *m.get(id).unwrap_or(&0);
        let ecosystems: Vec<Value> = shown(store)?
            .iter()
            .filter(|e| e.passes_through())
            .map(|e| {
                let id = e.id();
                json!({ "id": id, "name": e.name(), "checked": of(&checked, id), "bytes": of(&bytes, id), "first": of(&first, id), "held": of(&held, id), "malware": of(&malware, id), "problems": problems.get(id).map_or(0, |p| p.len()) })
            })
            .collect();
        let busiest = store.query(
            "SELECT project, COUNT(*), SUM(bytes) FROM event WHERE at > ?1 AND project != '' AND result IN ('ok','warn') GROUP BY 1 ORDER BY 2 DESC LIMIT 6",
            [since],
            |r| Ok(json!({ "project": r.get::<_, String>(0)?, "n": r.get::<_, i64>(1)?, "bytes": r.get::<_, i64>(2)? })),
        )?;
        Ok(
            json!({ "now": now, "step": step, "series": series, "ecosystems": ecosystems, "projects": busiest, "traffic": traffic(store, since)? }),
        )
    }

    /// How much came through, and how much of that had come before, which a cache that lasts could have saved.
    fn traffic(store: &Store, since: i64) -> Result<Value, Error> {
        // One row for each file that came through whole, or in parts, which all count as one.
        const FILES: &str = "SELECT eco, package, version, file, COUNT(*) AS n, SUM(bytes) AS total, SUM(bytes) - MAX(bytes) AS again,
             json_group_array(DISTINCT project) FILTER (WHERE project != '') AS projects
             FROM event WHERE at > ?1 AND bytes > 0 AND result IN ('ok','warn') GROUP BY 1,2,3,4";
        let (total, first) = store
            .query(
                "SELECT COALESCE(SUM(bytes), 0), MIN(at) FROM event WHERE at > ?1 AND bytes > 0 AND result IN ('ok','warn')",
                [since],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)),
            )?
            .pop()
            .unwrap_or_default();
        let again: i64 = store
            .query(&format!("SELECT COALESCE(SUM(again), 0) FROM ({FILES}) WHERE file != ''"), [since], |r| r.get(0))?
            .pop()
            .unwrap_or(0);
        let rows = store.query(&format!("{FILES} HAVING file != '' AND n > 1 ORDER BY again DESC LIMIT 10"), [since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut repeated = Vec::with_capacity(rows.len());
        for (eco, package, version, file, n, bytes, projects) in rows {
            let projects: Vec<String> = serde_json::from_str(&projects)?;
            repeated.push(json!({ "ecosystem": eco, "name": name(&eco), "package": package, "version": version, "file": file, "n": n, "bytes": bytes, "projects": projects }));
        }
        Ok(json!({ "total": total, "again": again, "since": first, "repeated": repeated }))
    }
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn the_figures_are_the_same_as_before_for_every_period() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("t.db")).unwrap();
    let mut rng = Rng(0xDEAD_BEEF_1234_5678);
    let now = now();
    const RESULTS: [&str; 10] = ["ok", "ok", "ok", "warn", "too-new", "unknown-date", "unsigned", "malware", "untrusted", "denied"];
    for i in 0..4000u64 {
        let pypi = rng.below(3) == 0;
        // Files that come again are named, some are not named at all, and a few have no size.
        let file = if rng.below(5) == 0 { String::new() } else { format!("file-{}", rng.below(300)) };
        store.record(Event {
            at: now - rng.below(400 * 86_400) as i64,
            eco: if pypi { "pypi" } else { "npm" },
            package: format!("package-{}", rng.below(60)),
            version: format!("1.{}.0", rng.below(5)),
            result: RESULTS[rng.below(RESULTS.len() as u64) as usize],
            project: if rng.below(6) == 0 { String::new() } else { format!("/work/project-{}", rng.below(9)) },
            tool: "npm".into(),
            file,
            // Distinct sizes, so that no two files are equally often repeated and the order of the list is not a matter of taste.
            bytes: if rng.below(8) == 0 { 0 } else { 1000 + i as i64 * 7 + rng.below(5) as i64 },
            ..Default::default()
        });
    }
    store.flush();
    for days in [1, 7, 30, 90, 91, 365] {
        let (new, old) = (statistics(&store, days, now).unwrap(), before::statistics(&store, days, now).unwrap());
        // The lists of projects are sets.
        let sorted = |mut v: Value| {
            if let Some(all) = v["traffic"]["repeated"].as_array_mut() {
                for r in all {
                    r["projects"].as_array_mut().unwrap().sort_by_key(|p| p.to_string());
                }
            }
            v
        };
        assert_eq!(sorted(new.clone()), sorted(old), "{days} days");
        assert!(new["series"].as_array().is_some_and(|s| !s.is_empty()), "{days} days has something to compare");
    }
}

//! How long each question of the window takes on a Mac with a lot of history. Run with
//! `cargo test -p guardiand --release timings -- --ignored --nocapture`.

use super::*;
use guardian_core::{
    advisory::{Advisory, End, Entry, Parsed, Severity},
    store::{Event, HELD},
};
use std::{sync::Arc, time::Instant};

/// A small deterministic generator, so that every run asks the same questions.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn time(name: &str, mut f: impl FnMut()) {
    f();
    let mut each: Vec<f64> = (0..7)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    each.sort_by(f64::total_cmp);
    println!("{name:<46} median {:>8.2} ms   min {:>8.2} ms", each[3], each[0]);
}

#[test]
#[ignore = "a measurement, not a check"]
fn timings() {
    let npm = by_id("npm").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("t.db")).unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let now = now();

    let records: Vec<Parsed> = (0..400_000)
        .map(|i| Parsed {
            text: None,
            id: format!("GHSA-{i:06}"),
            entries: vec![Entry {
                eco: npm,
                package: format!("package-{}", i % 250_000),
                advisory: Advisory {
                    id: format!("GHSA-{i:06}"),
                    malware: i % 20 == 0,
                    severity: Severity::High,
                    ranges: vec![("".into(), End::Fixed(format!("1.{}.0", i % 20)))],
                    versions: vec![],
                    summary: "Something is wrong with this package".into(),
                    cves: vec![format!("CVE-2024-{i}")],
                    aliases: vec![],
                    published: String::new(),
                },
            }],
        })
        .collect();
    store.update_advisories(&records).unwrap();
    // A busy week: some thousand reports and some thousand malicious packages.
    let recent: Vec<Parsed> = records
        .into_iter()
        .step_by(50)
        .map(|mut r| {
            let day = store.day(now, rng.below(6) as i64).unwrap();
            r.entries[0].advisory.published = day;
            r
        })
        .collect();
    store.update_advisories(&recent).unwrap();

    // 120 project folders that exist, as they do on a Mac. Some are worktrees, some are scratch folders.
    let projects: Vec<String> = (0..120)
        .map(|i| {
            let d = dir.path().join(format!("Development/project-{i}"));
            std::fs::create_dir_all(d.join(".git")).unwrap();
            d.display().to_string()
        })
        .collect();
    // 150 versions in use per project, and a year of downloads of exactly those: 180 000 events.
    let mut pins: Vec<(usize, String, String)> = Vec::new();
    for (i, p) in projects.iter().enumerate() {
        let some: Vec<(String, String)> =
            (0..150).map(|_| (format!("package-{}", rng.below(150_000)), format!("1.{}.0", rng.below(20)))).collect();
        store.import("npm", p, now - 3600, &some).unwrap();
        pins.extend(some.into_iter().map(|(a, b)| (i, a, b)));
    }
    for i in 0..180_000u64 {
        let (project, package, version) = pins[rng.below(pins.len() as u64) as usize].clone();
        store.record(Event {
            at: now - rng.below(365 * 86_400) as i64,
            eco: "npm",
            package,
            version,
            result: if i % 40 == 0 { "too-new" } else { "ok" },
            project: projects[project].clone(),
            tool: "npm".into(),
            file: format!("f{}", i % 30_000),
            bytes: 40_000,
            ..Default::default()
        });
    }
    // Twenty-five versions that wait, and a day of heavy use.
    for (i, project) in projects.iter().take(25).enumerate() {
        store.record(Event {
            at: now - 600,
            eco: "npm",
            package: format!("waiting-{i}"),
            version: "2.0.0".into(),
            result: HELD,
            project: project.clone(),
            tool: "npm".into(),
            published: Some(now - 3600),
            ..Default::default()
        });
    }
    store.flush();

    // Downloads keep arriving while a screen loads: 300 a second, written behind.
    let store = Arc::new(store);
    let busy = std::env::var("BUSY").is_ok();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = busy.then(|| {
        let (store, stop, projects) = (store.clone(), stop.clone(), projects.clone());
        std::thread::spawn(move || {
            let mut rng = Rng(7);
            let mut n = 0u64;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                for _ in 0..30 {
                    n += 1;
                    store.record(Event {
                        at: now,
                        eco: "npm",
                        package: format!("package-{}", rng.below(150_000)),
                        version: format!("1.{}.0", rng.below(20)),
                        result: "ok",
                        project: projects[rng.below(120) as usize].clone(),
                        tool: "npm".into(),
                        file: format!("g{n}"),
                        bytes: 40_000,
                        ..Default::default()
                    });
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        })
    });
    println!("\n{}", if busy { "with downloads arriving" } else { "quiet" });
    let store = &*store;
    let run = |c: Value| answer(store, serde_json::from_value(c).unwrap()).unwrap();
    println!();
    println!("-- the pieces");
    time("  store.findings", || drop(store.findings(None).unwrap()));
    time("  sql: used rows that have advisories", || {
        drop(store.query("SELECT eco, package, version, json_group_array(project) FILTER (WHERE gone = 0), MAX(count > 0 AND gone = 0) FROM used u WHERE EXISTS(SELECT 1 FROM advisory a WHERE a.eco=u.eco AND a.package=u.package) GROUP BY eco, package, version", [], |r| r.get::<_, String>(0)).unwrap())
    });
    time("  sql: all used rows, grouped", || {
        drop(store.query("SELECT eco, package, version, json_group_array(project), MAX(count > 0 AND gone = 0) FROM used u GROUP BY eco, package, version", [], |r| r.get::<_, String>(0)).unwrap())
    });
    time("  sql: count of used", || {
        println!(
            "      rows: {:?}",
            store
                .query("SELECT COUNT(*), (SELECT COUNT(*) FROM advisory), (SELECT COUNT(*) FROM event) FROM used", [], |r| Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?
                )))
                .unwrap()
        )
    });
    let since = store.day(now, 6).unwrap();
    time("  published_since", || drop(store.published_since(&since).unwrap()));
    time("  judged (findings and what hides them)", || drop(judged(store, None).unwrap()));
    time("  find_owners", || find_owners(store).unwrap());
    time("  tidy", || tidy(store, now).unwrap());
    time("  differing", || drop(differing(store, 0).unwrap()));
    time("  moved", || drop(moved(store, 0).unwrap()));
    time("  waiting", || drop(pending(store, now).unwrap()));
    time("  traffic, a year", || drop(traffic(store, now - 365 * DAY).unwrap()));
    time("  event scan: series, a year", || {
        drop(store.query("SELECT strftime('%Y-%m', at, 'unixepoch', 'localtime'), eco, result, COUNT(*), SUM(bytes) FROM event WHERE at > ?1 GROUP BY 1,2,3", [now - 365 * DAY], |r| r.get::<_, i64>(3)).unwrap())
    });
    let year = now - 365 * DAY;
    time("  sql: buckets of 15 minutes", || {
        drop(
            store
                .query(
                    "SELECT at / 900, eco, result, COUNT(*), SUM(bytes) FROM event WHERE at > ?1 AND result != 'untrusted' GROUP BY 1,2,3",
                    [year],
                    |r| r.get::<_, i64>(3),
                )
                .unwrap(),
        )
    });
    time("  sql: day by plain division", || {
        drop(
            store
                .query("SELECT at / 86400, eco, result, COUNT(*), SUM(bytes) FROM event WHERE at > ?1 GROUP BY 1,2,3", [year], |r| {
                    r.get::<_, i64>(3)
                })
                .unwrap(),
        )
    });
    time("  sql: files, once", || {
        drop(store.query("SELECT eco, package, version, file, COUNT(*), SUM(bytes), MAX(bytes) FROM event WHERE at > ?1 AND bytes > 0 AND result IN ('ok','warn') GROUP BY 1,2,3,4", [year], |r| r.get::<_, i64>(4)).unwrap())
    });
    time("  sql: malware versions", || {
        drop(store.query("SELECT eco, COUNT(*) FROM (SELECT DISTINCT eco, package, version FROM event WHERE at > ?1 AND result = 'malware') GROUP BY 1", [year], |r| r.get::<_, i64>(1)).unwrap())
    });
    time("  sql: first seen", || {
        drop(store.query("SELECT eco, COUNT(*) FROM (SELECT eco FROM used GROUP BY eco, package, version HAVING MIN(first) > ?1 AND MAX(count) > 0) GROUP BY 1", [year], |r| r.get::<_, i64>(1)).unwrap())
    });
    println!("-- the questions");
    time("overview", || drop(run(json!({ "command": "overview" }))));
    time("packages, all", || drop(run(json!({ "command": "packages", "search": "", "state": "all" }))));
    time("packages, search", || drop(run(json!({ "command": "packages", "search": "package-1234", "state": "all" }))));
    time("packages, problems only", || drop(run(json!({ "command": "packages", "search": "", "state": "problem" }))));
    time("packages, one project", || drop(run(json!({ "command": "packages", "search": "", "state": "all", "project": projects[3] }))));
    time("projects", || drop(run(json!({ "command": "projects" }))));
    time("statistics, 30 days", || drop(run(json!({ "command": "statistics", "days": 30 }))));
    time("statistics, 365 days", || drop(run(json!({ "command": "statistics", "days": 365 }))));
    time("feed, all ratings", || drop(run(json!({ "command": "feed", "all": true, "every": true }))));
    time("feed", || drop(run(json!({ "command": "feed" }))));
    time("advisories, all", || drop(run(json!({ "command": "advisories", "search": "" }))));
    time("advisories, search", || drop(run(json!({ "command": "advisories", "search": "package-12" }))));
    time("settings", || drop(run(json!({ "command": "settings" }))));
    time("history, 30 days", || drop(run(json!({ "command": "history", "days": 30 }))));
    time("details of a version", || {
        drop(run(json!({ "command": "details", "ecosystem": "npm", "package": "package-12", "version": "1.2.0" })))
    });
    time("notices", || drop(run(json!({ "command": "notices", "since": now - 86_400 }))));
    time("commits", || drop(run(json!({ "command": "commits" }))));
    time("status (as the proxy side asks)", || drop(control::status(store).unwrap()));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(w) = writer {
        w.join().unwrap();
    }
}

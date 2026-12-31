//! The decision for a version, and the database it relies on. A listing is decided version by version, so `evaluate` runs
//! once per release of a package, and the lookups run for every package that is asked for.

use guardian_bench::{Suite, black_box, data::Rng};
use guardian_core::{
    DAY, Date, Policy, Store,
    advisory::{self, Advisory, End, Entry, Parsed, Severity},
    policy::{Approval, Trust},
    store::{Checked, Listing},
};
use guardian_registry::{ALL, Ecosystem};
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

fn eco(id: &str) -> &'static dyn Ecosystem {
    *ALL.iter().find(|e| e.id() == id).expect("ecosystem exists")
}

const NOW: i64 = 1_800_000_000;

/// The rules of a person who uses the app for a while: trusted publishers, denied packages and approvals.
fn policy() -> Policy {
    let mut p = Policy { min_age: 7 * DAY, signed: vec!["cargo".into()], ..Policy::default() };
    for i in 0..60 {
        p.trusted.push(Trust { eco: "npm".into(), pattern: format!("@scope{i}/*") });
        p.trusted.push(Trust { eco: "maven".into(), pattern: format!("com.company{i}.*") });
    }
    for i in 0..30 {
        p.denied.push(Trust { eco: "npm".into(), pattern: format!("bad-package-{i}") });
        p.unsigned.push(Trust { eco: "cargo".into(), pattern: format!("internal-{i}") });
    }
    for i in 0..100 {
        p.approvals.push(Approval {
            eco: Some("npm".into()),
            package: Some(format!("approved-{i}")),
            version: Some("1.0.0".into()),
            expires: (i % 3 == 0).then_some(NOW + i * DAY),
            published: None,
        });
    }
    p
}

fn versions(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{}.{}.{}", i / 100, (i / 10) % 10, i % 10)).collect()
}

fn advisories(n: usize, malware: bool) -> Vec<Advisory> {
    (0..n)
        .map(|i| Advisory {
            id: format!("GHSA-{i:04}"),
            malware,
            severity: Severity::High,
            ranges: vec![(format!("{}.0.0", i % 5), End::Fixed(format!("{}.5.0", i % 5 + 1)))],
            versions: Vec::new(),
            summary: "A problem".into(),
            cves: vec![],
            aliases: vec![],
            published: String::new(),
        })
        .collect()
}

/// A record as OSV publishes it.
fn osv(i: usize) -> String {
    format!(
        r#"{{"schema_version":"1.6.0","id":"GHSA-{i:04}-aaaa-bbbb","modified":"2025-01-01T00:00:00Z","published":"2024-01-01T00:00:00Z",
"aliases":["CVE-2024-{i:05}"],"summary":"Prototype pollution in package-{i}","details":"{}",
"severity":[{{"type":"CVSS_V3","score":"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}}],
"affected":[{{"package":{{"ecosystem":"npm","name":"package-{i}"}},"ranges":[{{"type":"SEMVER","events":[{{"introduced":"0"}},{{"fixed":"1.2.{}"}}]}}],
"versions":["1.0.0","1.0.1","1.1.0","1.2.0"]}}],
"references":[{{"type":"WEB","url":"https://example.org/{i}"}}],"database_specific":{{"cwe_ids":["CWE-1321"],"severity":"HIGH","github_reviewed":true}}}}"#,
        "Long description of the problem. ".repeat(20),
        i % 9
    )
}

fn main() {
    let mut s = Suite::new("guardian-core");
    let (npm, maven) = (eco("npm"), eco("maven"));
    let p = policy();
    let old = Date::At(NOW - 90 * DAY);
    let new = Date::At(NOW - DAY);

    // One call is a version that passes, and the other three are the ways to be stopped.
    s.bench("policy/evaluate one old version", || p.evaluate(npm, black_box("left-pad"), black_box("1.3.0"), old, &[], NOW));
    s.bench("policy/evaluate one new version", || p.evaluate(npm, black_box("left-pad"), black_box("1.3.0"), new, &[], NOW));
    s.bench("policy/evaluate new, trusted publisher (last of 120)", || {
        p.evaluate(maven, black_box("com.company59.lib:core"), "2.0.0", new, &[], NOW)
    });
    let versions = versions(1500);
    let few = advisories(5, false);
    s.bench("policy/decide a listing of 1500 versions, 5 advisories", || {
        let dates: Vec<Date> = (0..versions.len()).map(|i| if i > 1450 { new } else { old }).collect();
        versions.iter().zip(&dates).filter(|(v, d)| p.evaluate(npm, "left-pad", v, **d, &few, NOW).is_block()).count()
    });
    let many = [advisories(60, false), advisories(20, true)].concat();
    s.bench("policy/decide a listing of 1500 versions, 80 advisories", || {
        versions.iter().filter(|v| p.evaluate(npm, "left-pad", v, old, &many, NOW).is_block()).count()
    });
    // The same decision, with what is the same for every version found once.
    s.bench("policy/rules: a listing of 1500 versions, 5 advisories", || {
        let rules = p.rules(npm, "left-pad", &few);
        versions.iter().enumerate().filter(|(i, v)| rules.evaluate(v, if *i > 1450 { new } else { old }, NOW).is_block()).count()
    });
    s.bench("policy/rules: a listing of 1500 versions, 80 advisories", || {
        let rules = p.rules(npm, "left-pad", &many);
        versions.iter().filter(|v| rules.evaluate(v, old, NOW).is_block()).count()
    });
    s.bench("policy/needs_signature, approvals 100", || p.needs_signature("cargo", black_box("serde"), "1.0.0", NOW));
    s.bench("policy/next_expiry", || p.next_expiry(black_box(NOW)));

    s.bench("advisory/parse an OSV record", || advisory::parse(black_box(osv(1).as_bytes())).unwrap().entries.len());
    let record = osv(2);
    s.bench_bytes("advisory/parse (without building it)", record.len() as u64, || advisory::parse(black_box(record.as_bytes())).unwrap());

    // Versions are compared by the rules of each ecosystem, in every `affects`.
    let adv = &many[3];
    s.bench("ecosystem/compare npm versions", || npm.compare(black_box("1.2.3-beta.4"), black_box("1.2.3")));
    s.bench("ecosystem/compare maven versions", || maven.compare(black_box("2.0.1.RELEASE"), black_box("2.0.1-SNAPSHOT")));
    s.bench("advisory/affects", || adv.affects(npm, black_box("3.5.1")));

    // The database, with as many records as OSV has.
    if s.wants("store/") {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("bench.db")).unwrap());
        let mut rng = Rng::new(11);
        let records: Vec<Parsed> = (0..60_000)
            .map(|i| Parsed {
                text: None,
                id: format!("GHSA-{i:06}"),
                entries: vec![Entry {
                    eco: npm,
                    package: format!("package-{}", i % 40_000),
                    advisory: Advisory {
                        id: format!("GHSA-{i:06}"),
                        malware: i % 50 == 0,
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
        for i in 0..200_000 {
            store.remember_checked(
                "npm",
                &format!("package-{}", i % 40_000),
                &format!("package-{}-1.{}.0.tgz", i % 40_000, i / 40_000),
                Checked {
                    version: format!("1.{}.0", i / 40_000),
                    date: Date::At(NOW - (rng.below(900) as i64) * DAY),
                    digest: None,
                    signed: false,
                },
            );
        }
        store.flush();
        // What the app's screens ask for: every package version a Mac has used, checked against the advisories.
        // Most packages have no advisory at all, so one in ten does here, which is about what OSV looks like.
        for project in 0..60 {
            let pins: Vec<(String, String)> =
                (0..100).map(|_| (format!("package-{}", rng.below(400_000)), format!("1.{}.0", rng.below(20)))).collect();
            store.import("npm", &format!("/Users/me/Development/project-{project}"), NOW, &pins).unwrap();
        }
        store.flush();
        s.bench("store/findings, 6000 versions in use (60000 advisories)", || store.findings(None).unwrap());
        s.bench("store/findings of one project", || store.findings(Some(black_box("/Users/me/Development/project-7"))).unwrap());
        let mut i = 0usize;
        s.bench("store/advisories of a package (60000 stored)", || {
            i = (i + 7919) % 40_000;
            store.advisories(npm, black_box(&format!("package-{i}"))).unwrap()
        });
        s.bench("store/advisories of a package without any", || store.advisories(npm, black_box("no-such-package")).unwrap());
        s.bench("store/checked, a file seen before (200000 stored)", || {
            i = (i + 7919) % 40_000;
            store.checked("npm", black_box(&format!("package-{i}")), &format!("package-{i}-1.1.0.tgz")).unwrap()
        });
        s.bench("store/checked, a file never seen", || store.checked("npm", black_box("package-1"), "package-1-9.9.9.tgz").unwrap());
        s.bench("store/published_at", || store.published_at("registry.npmjs.org", black_box("package-1"), "1.0.0").unwrap());
        s.bench("store/policy (shared copy)", || store.policy());
        s.bench("store/epoch", || store.epoch());

        // A listing of a large package, stored and read again.
        let body = bytes_of(1 << 20);
        store.save_listing(
            "registry.npmjs.org/big|a",
            Listing { etag: Some("\"x\"".into()), modified: None, gzip: false, fresh_until: NOW, body: body.clone() },
            NOW,
        );
        store.flush();
        s.bench_bytes("store/read a stored listing of 1 MiB", body.len() as u64, || {
            store.listing(black_box("registry.npmjs.org/big|a")).unwrap()
        });
        s.bench("store/remember a checked file (queued)", || {
            i += 1;
            store.remember_checked(
                "npm",
                "queued",
                &format!("queued-{i}.tgz"),
                Checked { version: "1.0.0".into(), date: Date::At(NOW), digest: None, signed: false },
            )
        });
        store.flush();
        s.bench("store/approve a version (policy reload, audit)", || {
            i += 1;
            store
                .approve(&Approval {
                    eco: Some("npm".into()),
                    package: Some(format!("a{i}")),
                    version: Some("1.0.0".into()),
                    expires: None,
                    published: None,
                })
                .unwrap()
        });
    }
    s.finish();
}

fn bytes_of(n: usize) -> Vec<u8> {
    let mut rng = Rng::new(3);
    (0..n).map(|_| b'a' + rng.below(26) as u8).collect()
}

//! The whole path of a request, from a package manager through the proxy to a registry: TLS, the decision, the rewrite of
//! a listing, and the check of a download while it streams. The registry here is local and answers at once, so what is
//! measured is the proxy, and the time of a bare pass-through request is the floor to compare with. Memory counts the
//! whole process, which holds the fake registry and the client as well.

mod common;

use common::*;
use guardian_bench::{Suite, black_box};
use guardian_core::policy::Approval;
use guardian_proxy::now;
use http::StatusCode;
use tokio::runtime::Runtime;

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

fn main() {
    let mut s = Suite::new("guardian-proxy");
    let rt = Runtime::new().unwrap();
    if !s.wants("proxy") && !s.wants("listing") && !s.wants("artifact") && !s.wants("pass") && !s.wants("concurrent") {
        s.finish();
        return;
    }
    let stack = rt.block_on(setup());
    let (client, store, registry) = (stack.client.clone(), stack.store.clone(), stack.registry.clone());

    npm(&registry, "small", 29, 1, 2_000);
    npm(&registry, "big", 1490, 10, 2_000);
    registry.put(&format!("{NPM}/-/ping"), &[], "pong");
    // The first answers fill every cache, and say that the setup is right.
    rt.block_on(async {
        let (status, body) = get(&client, &format!("{NPM}/small"), &[SHORT]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.len() > 1000);
        assert_eq!(get(&client, &format!("{NPM}/small/-/small-0.0.1.tgz"), &[]).await.0, StatusCode::OK);
        assert_eq!(get(&client, &format!("{NPM}/small/-/small-0.2.8.tgz"), &[]).await.0, StatusCode::OK);
        assert_eq!(get(&client, &format!("{NPM}/small/-/small-0.2.9.tgz"), &[]).await.0, StatusCode::FORBIDDEN, "a new version waits");
        assert_eq!(get(&client, &format!("{NPM}/big"), &[SHORT]).await.0, StatusCode::OK);
    });

    s.bench("pass/unrelated request (the floor)", || rt.block_on(get(&client, &format!("{NPM}/-/ping"), &[])));

    // The usual case of a build: the same listing again, and answered from memory.
    s.bench("listing/30 versions, in memory", || rt.block_on(get(&client, &format!("{NPM}/small"), &[SHORT])));
    s.bench("listing/30 versions, not modified (ETag)", || {
        rt.block_on(get(&client, &format!("{NPM}/small"), &[SHORT, ("if-none-match", "\"e\"")]))
    });
    s.bench("listing/1500 versions, in memory", || rt.block_on(get(&client, &format!("{NPM}/big"), &[SHORT])));
    // A change of any rule or advisory makes everything be decided again, from the database.
    s.bench("listing/30 versions, decided again from the database", || {
        store.advisories_changed();
        rt.block_on(get(&client, &format!("{NPM}/small"), &[SHORT]))
    });
    s.bench("listing/1500 versions, decided again from the database", || {
        store.advisories_changed();
        rt.block_on(get(&client, &format!("{NPM}/big"), &[SHORT]))
    });

    // Something that was downloaded before: its date and checksum are known.
    s.bench("artifact/known and allowed (2 KB)", || rt.block_on(get(&client, &format!("{NPM}/small/-/small-0.0.1.tgz"), &[])));
    s.bench("artifact/known and held back as too new", || rt.block_on(get(&client, &format!("{NPM}/small/-/small-0.2.9.tgz"), &[])));
    s.bench("artifact/an approved new version", || {
        rt.block_on(async {
            let approval = Approval {
                eco: Some("npm".into()),
                package: Some("small".into()),
                version: Some("0.2.9".into()),
                expires: None,
                published: None,
            };
            store.approve(&approval).unwrap();
            let r = get(&client, &format!("{NPM}/small/-/small-0.2.9.tgz"), &[]).await;
            store
                .revoke(store.approvals(now()).unwrap().iter().find(|(_, a)| a.version.as_deref() == Some("0.2.9")).map_or(0, |a| a.0))
                .unwrap();
            r
        })
    });
    // Seen for the first time: the listing is in the database, the file is not known yet.
    s.bench_batched(
        "artifact/first download of a version",
        || {
            store.flush();
            store.forget_files("npm", &[]).unwrap();
        },
        |()| rt.block_on(get(&client, &format!("{NPM}/small/-/small-0.0.2.tgz"), &[])),
    );

    // A large file is checked while it streams.
    if s.wants("artifact/") {
        npm(&registry, "large", 1, 0, 32 << 20);
        rt.block_on(get(&client, &format!("{NPM}/large"), &[SHORT]));
        s.bench_bytes("artifact/32 MiB, checked while streaming", 32 << 20, || {
            let (status, length) = rt.block_on(drain(&client, &format!("{NPM}/large/-/large-0.0.0.tgz")));
            assert_eq!((status, length), (StatusCode::OK, 32 << 20));
        });
    }

    // Many builds at once, with a download for each.
    s.bench("concurrent/64 known downloads at once", || {
        rt.block_on(async {
            let mut tasks = tokio::task::JoinSet::new();
            for i in 0..64 {
                let client = client.clone();
                tasks.spawn(async move { get(&client, &format!("{NPM}/small/-/small-{}.tgz", ver(i % 20 + 1)), &[]).await.0 });
            }
            let mut ok = 0;
            while let Some(r) = tasks.join_next().await {
                ok += usize::from(r.unwrap() == StatusCode::OK);
            }
            black_box(ok)
        })
    });
    s.finish();
}

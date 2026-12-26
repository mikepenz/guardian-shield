//! How much memory the service holds, as the system counts it, with the allocator that it really runs with. It is a
//! background service on a laptop, so what it keeps after a large listing counts as much as how fast it answers.

mod common;

use bytes::Bytes;
use common::*;
use guardian_bench::{memory::resident, report};
use guardian_proxy::allocator::{self, Allocator};
use http::StatusCode;
use std::time::Duration;
use tokio::runtime::Runtime;

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

const NPM: &str = "registry.npmjs.org";

fn main() {
    if std::env::args().any(|a| a == "--list") {
        println!("memory");
        return;
    }
    let rt = Runtime::new().unwrap();
    println!("\nguardian-proxy memory (resident, as the system counts it)");
    let stack = rt.block_on(setup());
    let (client, registry) = (stack.client.clone(), stack.registry.clone());
    // The documents are made first, and what making them left behind is given back, so that it is not counted.
    npm(&registry, "huge", 5_990, 10, 100);
    for i in 0..4 {
        npm(&registry, &format!("huge{i}"), 5_990, 10, 100);
    }
    registry.put(&format!("{NPM}/-/ping"), &[], Bytes::from_static(b"pong"));
    allocator::release();
    // This process holds the fake registry and the client as well. What matters is how much each step adds.
    let settle = || std::thread::sleep(Duration::from_millis(300));
    settle();
    let start = resident();
    report("the proxy is up and the registry has its documents", start);
    let big = registry.0.lock().unwrap().get(&format!("{NPM}/huge")).map_or(0, |f| f.1.len() as u64);
    report("  one listing of 6000 versions is", big);

    rt.block_on(async { assert_eq!(get(&client, &format!("{NPM}/-/ping"), &[]).await.0, StatusCode::OK) });
    settle();
    let warm = resident();
    report("after the first request (connections, caches)", warm);

    rt.block_on(async { assert_eq!(drain_listing(&client, &format!("{NPM}/huge")).await, StatusCode::OK) });
    settle();
    report("after one listing was fetched, decided and served", resident());

    // Four at once, for four builds.
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let watcher = {
        let (peak, stop) = (peak.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                peak.fetch_max(resident(), std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    rt.block_on(async {
        let mut tasks = tokio::task::JoinSet::new();
        for i in 0..4 {
            let client = client.clone();
            tasks.spawn(async move { drain_listing(&client, &format!("{NPM}/huge{i}")).await });
        }
        while let Some(r) = tasks.join_next().await {
            assert_eq!(r.unwrap(), StatusCode::OK);
        }
    });
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    watcher.join().unwrap();
    report("highest while four such listings were handled at once", peak.load(std::sync::atomic::Ordering::Relaxed));
    settle();
    report("after those four finished", resident());

    // The service drops what it keeps and gives memory back once nothing was asked for a while.
    if std::env::args().any(|a| a == "--quick") {
        allocator::release();
    } else {
        println!("  (waiting for the service to be idle: 25 s, or use --quick)");
        rt.spawn(stack.engine.clone().trim());
        std::thread::sleep(Duration::from_secs(25));
    }
    settle();
    let released = resident();
    report("after the service was idle", released);
    report("  more than before the first request", released.saturating_sub(warm));

    // What it keeps for the next request: the listing is still answered from memory.
    println!();
}

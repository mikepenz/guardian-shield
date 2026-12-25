//! Measures reading and rewriting a listing: `listing <ecosystem id> <file>`
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let eco = guardian_registry::by_id(&args[1]).expect("ecosystem");
    let body = std::fs::read(&args[2]).unwrap();
    let best = |f: &dyn Fn()| {
        (0..20)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap_or(Duration::ZERO)
    };
    let n = eco.parse(&body).expect("listing").releases.len();
    let hidden: Vec<bool> = (0..n).map(|i| i + 1 == n).collect();
    let version = eco.parse(&body).unwrap().releases[n - 1].version.clone();
    println!(
        "{} KB, {n} releases: parse {:.2?}, hide {:.2?}, proof {:.2?}",
        body.len() / 1024,
        best(&|| drop(eco.parse(&body))),
        best(&|| drop(eco.hide(&body, &hidden))),
        best(&|| drop(eco.proof(&body, "", &version, "")))
    );
}

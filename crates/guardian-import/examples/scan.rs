//! Scans the usual folders and the caches of whoever runs it. Prints numbers only, never names.
//!
//! `scripts/cargo run --release -p guardian-import --example scan`

use guardian_import::{Item, Progress, caches, projects, usual_folders};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Mutex, atomic::AtomicBool},
    time::Instant,
};

fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"));
    let (stop, last) = (AtomicBool::new(false), Mutex::new(Progress::default()));

    let start = Instant::now();
    let folders = usual_folders(&home);
    let locked = projects(&folders, &stop, &|p| *last.lock().unwrap() = p);
    let took = start.elapsed();
    let Progress { folders: walked, lockfiles, .. } = last.into_inner().unwrap();
    let owners: HashSet<&str> = locked.iter().map(|i| i.project.as_str()).collect();
    println!(
        "projects: {took:.2?}, {} usual folders, {walked} folders walked, {lockfiles} lockfiles, {} projects",
        folders.len(),
        owners.len()
    );
    count(&locked);

    let start = Instant::now();
    let cached = caches(&home, &stop);
    println!("caches: {:.2?}", start.elapsed());
    count(&cached);
}

fn count(items: &[Item]) {
    let mut counts = BTreeMap::new();
    items.iter().for_each(|i| *counts.entry(i.ecosystem).or_insert(0) += 1);
    println!("  {} packages {counts:?}", items.len());
}

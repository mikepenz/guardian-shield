//! What a person waits for at every `git commit`: the check of the staged change, in a real repository. Most of it is
//! Git itself, so what counts here is how often Git is started and how much of its output is read.

use guardian_bench::{Suite, black_box, data};
use guardian_commit::{Allowed, Git, staged, updates};
use std::{fs, path::Path, process::Command};

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Bench")
        .env("GIT_AUTHOR_EMAIL", "bench@example.org")
        .env("GIT_COMMITTER_NAME", "Bench")
        .env("GIT_COMMITTER_EMAIL", "bench@example.org")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A repository with `files` files committed, and `commits` more commits that change one of them.
fn repository(files: usize, commits: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    for i in 0..files {
        write(dir.path(), &format!("src/m{}/f{i}.rs", i % 10), &data::source_code(3_000, i as u64));
    }
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    for c in 0..commits {
        write(dir.path(), "src/m0/f0.rs", &data::source_code(3_000, 1_000 + c as u64));
        git(dir.path(), &["commit", "-q", "-am", &format!("change {c}")]);
    }
    dir
}

fn main() {
    let mut s = Suite::new("guardian-commit");
    let hook = |dir: &Path| {
        let g = Git::new(dir);
        move || staged(black_box(&g), false, true).unwrap()
    };

    if s.wants("staged/1 file") {
        let repo = repository(50, 0);
        write(repo.path(), "src/m0/f0.rs", &format!("{}{}", data::source_code(3_000, 0), data::source_code(800, 99)));
        git(repo.path(), &["add", "-A"]);
        s.bench("staged/1 file, 20 lines (the usual commit)", hook(repo.path()));
        let g = Git::new(repo.path());
        s.bench("staged/1 file, 20 lines, with names", || staged(black_box(&g), true, true).unwrap());
    }

    if s.wants("staged/nothing") {
        let repo = repository(50, 0);
        s.bench("staged/nothing staged", hook(repo.path()));
    }

    if s.wants("staged/100 files") {
        let repo = repository(10, 0);
        for i in 0..100 {
            write(repo.path(), &format!("new/d{}/g{i}.rs", i % 7), &data::source_code(8_000, 500 + i));
        }
        git(repo.path(), &["add", "-A"]);
        s.bench("staged/100 new files of 8 KB", hook(repo.path()));
    }

    if s.wants("staged/lockfile") {
        let repo = repository(10, 0);
        write(repo.path(), "package-lock.json", &data::lockfile(6000, 3));
        git(repo.path(), &["add", "-A"]);
        s.bench("staged/lockfile with 6000 packages (1.5 MB)", hook(repo.path()));
    }

    // A manifest is read whole, as it is and as it was.
    if s.wants("staged/manifest") {
        let repo = repository(10, 0);
        let manifest = |more: &str| {
            let all: String = (0..150).map(|i| format!("    \"package-{i}\": \"1.0.{i}\",\n")).collect();
            format!("{{\n  \"dependencies\": {{\n{all}    \"last\": \"{more}\"\n  }}\n}}\n")
        };
        write(repo.path(), "package.json", &manifest("1.0.0"));
        git(repo.path(), &["add", "-A"]);
        git(repo.path(), &["commit", "-q", "-m", "manifest"]);
        write(repo.path(), "package.json", &manifest("2.0.0"));
        git(repo.path(), &["add", "-A"]);
        s.bench("staged/manifest with 150 dependencies changed", hook(repo.path()));
    }

    if s.wants("staged/30 binary") {
        let repo = repository(10, 0);
        for i in 0..30 {
            let mut bytes = data::source_code(2_000, i).into_bytes();
            bytes.push(0);
            fs::create_dir_all(repo.path().join("img")).unwrap();
            fs::write(repo.path().join(format!("img/b{i}.png")), bytes).unwrap();
        }
        git(repo.path(), &["add", "-A"]);
        s.bench("staged/30 binary files", hook(repo.path()));
    }

    // A secret that was found has to be looked for in the history, since a rebase brings old ones back in.
    if s.wants("staged/secret") || s.wants("allowed/") {
        let repo = repository(20, 300);
        let token = format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17");
        write(repo.path(), "src/m0/f0.rs", &format!("{}const T: &str = \"{token}\";\n", data::source_code(3_000, 0)));
        git(repo.path(), &["add", "-A"]);
        let g = Git::new(repo.path());
        s.bench("staged/secret found, history of 300 commits", || staged(black_box(&g), false, true).unwrap());

        // The list of what a person let through, as the service writes it.
        let allowed = repo.path().join("allowed.json");
        let ids: Vec<String> = (0..2000).map(|i| format!("{i:064x}")).collect();
        fs::write(&allowed, format!("{{\"salt\":\"{}\",\"allowed\":{}}}", "s".repeat(64), serde_json::to_string(&ids).unwrap())).unwrap();
        s.bench("allowed/read a list of 2000", || Allowed::read(black_box(&allowed)).unwrap());
        let list = Allowed::read(&allowed).unwrap();
        let found = staged(&g, false, true).unwrap().findings;
        s.bench("allowed/fingerprints of a finding, and the lookup", || {
            for f in &found {
                black_box(list.has(&list.ids("/repo", f)));
            }
        });
    }

    // Git calls it as a branch moves, with a line for each.
    if s.wants("updates/") {
        let repo = repository(20, 5);
        let g = Git::new(repo.path());
        let (old, new) = (git(repo.path(), &["rev-parse", "HEAD~1"]), git(repo.path(), &["rev-parse", "HEAD"]));
        let now = i64::try_from(std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()).unwrap();
        // Everything is known already, which is what a push of old commits looks like.
        s.bench("updates/branch moved, commit is reachable", || updates(black_box(&g), &format!("{old} {new} HEAD\n"), now, true).unwrap());
    }
    s.finish();
}

//! What a commit may add, in a real repository: exact versions, and nothing that can stand for another tomorrow.

use guardian_commit::{Allowed, Check, Git, staged, updates};
use std::{fs, path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.org")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.org")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    git(dir, &["add", "--", file]);
}

fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    write(dir.path(), "README.md", "x\n");
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    dir
}

/// As Git runs the check: with its own name and settings, not those of whoever runs the tests.
fn open(dir: &Path) -> Git {
    let mut git = Git::new(dir);
    let env = [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_COMMITTER_NAME", "Test"),
        ("GIT_COMMITTER_EMAIL", "test@example.org"),
    ];
    git.env = env.map(|(k, v)| (k.to_owned(), v.into())).to_vec();
    git
}

fn found(check: &Check) -> Vec<(&str, usize, &str, &str)> {
    let mut all: Vec<_> = check.findings.iter().map(|f| (f.file.as_str(), f.line, f.kind, f.hint.as_str())).collect();
    all.sort_unstable();
    all
}

const SHA: &str = "0123456789012345678901234567890123456789";

#[test]
fn what_was_open_already_is_no_reason_to_stop() {
    let dir = repository();
    let package = "{\n  \"dependencies\": {\n    \"old\": \"^1.0.0\"\n  }\n}\n";
    write(dir.path(), "web/package.json", package);
    git(dir.path(), &["commit", "-q", "-m", "as it was"]);

    // The old line gets a comma, and moves: it is not new. The added one is.
    write(
        dir.path(),
        "web/package.json",
        "{\n  \"name\": \"w\",\n  \"dependencies\": {\n    \"old\": \"^1.0.0\",\n    \"new\": \"^2.0.0\"\n  }\n}\n",
    );
    let git_ = open(dir.path());
    let check = staged(&git_, false, true).unwrap();
    assert_eq!(found(&check), [("web/package.json", 5, "unpinned dependency", "new ^2.0.0")]);
    assert!(check.findings[0].stop);
    assert_eq!(found(&staged(&git_, false, false).unwrap()), []);

    // A changed range is new, and an exact version is fine.
    write(dir.path(), "web/package.json", "{\n  \"dependencies\": {\n    \"old\": \"^3.0.0\",\n    \"new\": \"2.0.0\"\n  }\n}\n");
    assert_eq!(found(&staged(&git_, false, true).unwrap()), [("web/package.json", 3, "unpinned dependency", "old ^3.0.0")]);
}

#[test]
fn workflows_commands_and_every_manifest_are_read() {
    let dir = repository();
    let d = dir.path();
    write(
        d,
        ".github/workflows/ci.yml",
        &format!(
            "jobs:\n  a:\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/cache@{SHA} # v4\n      - uses: ./local\n      - uses: docker://alpine:3\n      - run: npx tool@latest\n      # - run: npx gone@latest\n"
        ),
    );
    write(d, "scripts/get.sh", "go install example.org/x@latest\n");
    write(d, "Cargo.toml", "[dependencies]\na = \"1\"\nb = \"=1.0.0\"\n");
    write(d, "a b/requirements.txt", "c>=1\nd==1.0\n");
    write(d, "app/build.gradle", "dependencies { implementation 'g:e:1.+' }\n");
    write(d, "Gemfile", "gem 'f'\n");
    write(d, "node_modules/x/package.json", "{\"dependencies\":{\"y\":\"*\"}}\n");
    write(d, "go.mod", "module m\nrequire example.org/z v1.0.0\n");
    let check = staged(&open(d), false, true).unwrap();
    assert_eq!(
        found(&check),
        [
            (".github/workflows/ci.yml", 4, "unpinned action", "actions/checkout v4"),
            (".github/workflows/ci.yml", 7, "unpinned action", "docker image alpine:3"),
            (".github/workflows/ci.yml", 8, "unpinned command", "tool latest"),
            ("Cargo.toml", 2, "unpinned dependency", "a 1"),
            ("Gemfile", 1, "unpinned dependency", "f any version"),
            ("a b/requirements.txt", 1, "unpinned dependency", "c >=1"),
            ("app/build.gradle", 1, "unpinned dependency", "g:e 1.+"),
            ("scripts/get.sh", 1, "unpinned command", "example.org/x latest"),
        ],
        "{check:?}"
    );
}

#[test]
fn what_a_person_lets_through_stays_through_for_that_definition() {
    let dir = repository();
    write(dir.path(), "Cargo.toml", "[dependencies]\na = \"1\"\n");
    let git_ = open(dir.path());
    let first = staged(&git_, false, true).unwrap().findings.remove(0);
    let file = dir.path().join("commits.json");
    fs::write(&file, format!("{{\"salt\":\"{}\",\"allowed\":[]}}", "s".repeat(64))).unwrap();
    let allowed = Allowed::read(&file).unwrap();
    // A file without the setting, as written before it, means that it is on.
    assert!(allowed.pinned);
    write(dir.path(), "Cargo.toml", "[dependencies]\na = \"2\"\n");
    let second = staged(&git_, false, true).unwrap().findings.remove(0);
    assert_ne!(allowed.ids("r", &first).here, allowed.ids("r", &second).here);
    fs::write(&file, format!("{{\"salt\":\"{}\",\"allowed\":[],\"pinned\":false}}", "s".repeat(64))).unwrap();
    assert!(!Allowed::read(&file).unwrap().pinned);
}

#[test]
fn a_merge_and_a_rebase_add_nothing_of_their_own() {
    let dir = repository();
    let d = dir.path();
    git(d, &["switch", "-q", "-c", "side"]);
    write(d, "Cargo.toml", "[dependencies]\na = \"1\"\n");
    git(d, &["commit", "-q", "-m", "side"]);
    git(d, &["switch", "-q", "main"]);
    write(d, "other.txt", "y\n");
    git(d, &["commit", "-q", "-m", "main"]);
    git(d, &["merge", "-q", "--no-ff", "--no-commit", "side"]);
    assert_eq!(found(&staged(&open(d), false, true).unwrap()), []);
    git(d, &["commit", "-q", "-m", "merged"]);
    let now = i64::try_from(std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()).unwrap();
    // A commit made with `--no-verify` is still seen as the branch moves.
    let old = git(d, &["rev-parse", "HEAD"]);
    write(d, "Gemfile", "gem 'f'\n");
    git(d, &["commit", "-q", "-m", "skipped"]);
    let new = git(d, &["rev-parse", "HEAD"]);
    git(d, &["reset", "-q", "--soft", &old]);
    git(d, &["reflog", "expire", "--expire=all", "--all"]);
    fs::remove_file(d.join(".git/ORIG_HEAD")).unwrap();
    let check = updates(&open(d), &format!("{old} {new} refs/heads/main\n"), now, true).unwrap();
    assert_eq!(found(&check), [("Gemfile", 1, "unpinned dependency", "f any version")]);
}

#[test]
fn an_image_that_was_there_stays_and_a_new_one_needs_a_digest() {
    let dir = repository();
    let d = dir.path();
    write(d, "Dockerfile", "ARG NODE=20\nFROM node:${NODE}\n");
    git(d, &["commit", "-q", "-m", "as it was"]);

    write(d, "Dockerfile", "ARG NODE=20\nFROM node:${NODE}\nRUN true\nCOPY --from=nginx:1 /a /a\n");
    assert_eq!(found(&staged(&open(d), false, true).unwrap()), [("Dockerfile", 4, "unpinned image", "nginx 1")]);

    // Another default is another image, though the line that builds on it stays.
    write(d, "Dockerfile", "ARG NODE=22\nFROM node:${NODE}\n");
    assert_eq!(found(&staged(&open(d), false, true).unwrap()), [("Dockerfile", 2, "unpinned image", "node 22")]);
}

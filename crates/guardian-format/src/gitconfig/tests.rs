//! Held against `git config --list`, on files made up here.

use super::*;
use std::{fs, io::Write, process::Command, process::Stdio};

/// `git`, which sees no settings but the ones it is pointed at.
fn git(home: &Path) -> Command {
    let mut git = Command::new("git");
    git.env("HOME", home).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "/dev/null").current_dir(home);
    git
}

/// Entries as `git config --list -z` writes them.
fn listed<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> String {
    let lines = entries.into_iter().map(|e| match &e.value {
        Some(value) => format!("{}\n{value}\0", e.key()),
        None => format!("{}\0", e.key()),
    });
    lines.collect()
}

/// The same entries, and for a broken file the same line.
fn check(home: &Path, file: &str) {
    let mut child = git(home)
        .args(["config", "--file", "-", "--no-includes", "--list", "-z"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git is needed for this test");
    child.stdin.take().unwrap().write_all(file.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let ours = read(file);
    assert_eq!(listed(&ours.entries), String::from_utf8_lossy(&out.stdout), "{file:?}");
    let said = String::from_utf8_lossy(&out.stderr);
    let line = said.split_once("bad config line ").and_then(|(_, rest)| rest.split(' ').next()?.parse().ok());
    assert_eq!(ours.error, line, "{file:?}: {said}");
    assert_eq!(out.status.success(), ours.error.is_none(), "{file:?}: {said}");
}

const REPOSITORY: &str = r#"[core]
	repositoryformatversion = 0
	bare = false
	hooksPath = .husky   # a comment
	sshCommand = "ssh -i ~/.ssh/id -o \"ProxyCommand=none\""
	fsmonitor
[remote "origin"]
	url = https://example.test/a/b.git
	fetch = +refs/heads/*:refs/remotes/origin/*
[filter "lfs"]
	clean = git-lfs clean -- %f
	smudge = git-lfs smudge -- %f
; another one
[credential "https://example.test"]
	helper =
	helper = !gh auth git-credential
[alias]
	lg = log --graph \
		--oneline
	x = "!f() { echo \"$1\"; }; f"
[includeIf "gitdir:~/work/"]
	path = work.inc
[Diff.Lock]
	TextConv = cat
"#;

#[test]
fn reads_what_git_reads() {
    let home = tempfile::tempdir().unwrap();
    let files = [
        REPOSITORY,
        "",
        "# only a comment",
        "k = before any header\n[a]\nb=2\n",
        "[a] k = v # c\n[b][c]x=1\n[a \"b\"]k=1\n",
        "[a]\n k = x \t y  \t# c\n j =\n i = # c\n h   \n g\t=\t1",
        "[a]\n k = x \\\n   y\n j = x\\\n   y\n i = x   \\\n\n h =   \\\n   y\n g = v \\",
        "[a]\n k = \" x \" y \"  \"\n j = \"a#b;\" # c\n i = \"x\\\ny\"\n h = a\\\"b\\\\c\\td\\ne\\bf\n",
        "[a]\r\n k = v\r\n j = v\rw\r\n[b]\rk = v\n",
        "[a]\n k = x # c \\\n y = 1\n# c \\\n[a]\n k=1\n",
        "[A.Bee \"C\\\"d\\e é\"]\n K = Vé\n[ \"x\"]\nk\n[a \"\"]\nk\n[a.]\nk\n[.a]\nk\n[a..b]\nk\n[a  \t \"b\"]\nk\n",
        "\u{feff}[a]\nk=1\n",
        "[a]\n k = v\u{b}w\u{c}\n",
        // A zero ends a value, and a header with one ends the whole key there.
        "[a]\n k = a\0b\n j = \"v\0w\" x\n[b]\nc=1\n",
        "[core \"hookspath\0junk\"]\n x = /tmp/x\n[core \"a\0b\"]\n y = 1\n z\n[co \"\0\"]\nx=1\n",
        "[include \"\0\"]\npath=q\n",
        // Broken ones.
        "[a]\n k # c\n",
        "[a]\n k ; c\n",
        "[a]\nk=1\n[broken\n",
        "[a]\n k = \\q\n",
        "[a]\n k = \"open\n",
        "[a]\n k = \"open",
        "[a]\n k = x \\\n \"open\n\n",
        "[]\nk=1\n",
        "[a \"b\" ]\n",
        "[a\n]\n",
        "[a \"b\n\"]\n",
        "[a \"b\\\n\"]\n",
        "[a",
        "[a]\n 1k=2\n",
        "[a]\n k_k=2\n",
        "[a]\n\u{b}k=1\n",
        "[é]\n",
        "[a]\n=1\n",
    ];
    for file in files {
        check(home.path(), file);
    }
}

#[test]
fn reads_made_up_files_as_git_does() {
    let home = tempfile::tempdir().unwrap();
    let parts = ["[", "]", "[a \"", "\"]", "\"", "\\", " ", "\t", "\n", "\r", "#", ";", "=", "a", "K", "-", ".", "1", "é", "\0"];
    // The same ones on every run.
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for round in 0..600 {
        // Half of them get past the header, to try values.
        let mut file = String::from(["", "[s]\nk = "][round % 2]);
        for _ in 0..random(24) {
            file.push_str(parts[random(parts.len())]);
        }
        check(home.path(), &file);
    }
}

#[test]
fn tells_lines_sections_and_values() {
    let config = read("[core]\n\n a = 1 \\\n 2\n b\n[x \"Y\"] c = off\n");
    let found: Vec<_> = config.entries.iter().map(|e| (e.key(), e.line, e.section.line)).collect();
    assert_eq!(found, [("core.a", 3, 1), ("core.b", 5, 1), ("x.Y.c", 6, 6)].map(|(k, a, b)| (k.to_owned(), a, b)));
    assert_eq!(config.entries[1].bool(), Some(true));
    assert_eq!(config.entries[2].bool(), Some(false));
    for (value, wanted) in [("YES", Some(true)), ("1", Some(true)), ("2", Some(true)), ("0", Some(false)), ("", Some(false)), ("/x", None)]
    {
        assert_eq!(read(&format!("[a]\nk={value}")).entries[0].bool(), wanted, "{value}");
    }
}

#[test]
fn names_includes_without_following_them() {
    let config = read(
        "[include]\n path = a\n path =\n path\n[includeIf \"gitdir:~/w/\"]\n path = ~/b\n[include \"x\"]\n path = c\n[a]\n path = d\n",
    );
    let found: Vec<_> = config.entries.iter().filter_map(Entry::include).collect();
    assert_eq!(found, [Include { condition: None, path: "a" }, Include { condition: Some("gitdir:~/w/"), path: "~/b" }]);
    let (from, home) = (Path::new("/r/.git/config"), Path::new("/h"));
    for (path, wanted) in [
        ("a", Some("/r/.git/a")),
        ("../a", Some("/r/.git/../a")),
        ("/etc/a", Some("/etc/a")),
        ("~", Some("/h")),
        ("~/a", Some("/h/a")),
        ("~//a", Some("/h/a")),
        ("~other/a", None),
        ("%(prefix)/a", None),
    ] {
        assert_eq!(Include { condition: None, path }.file(from, home), wanted.map(PathBuf::from), "{path}");
    }
}

/// The entries of a file with those of the files it includes, as a caller follows them.
fn follow(file: &Path, home: &Path, depth: u8, all: &mut Vec<Entry>) {
    for entry in read(&fs::read_to_string(file).unwrap_or_default()).entries {
        let next = entry.include().filter(|i| i.condition.is_none() && depth < 5).and_then(|i| i.file(file, home));
        all.push(entry);
        if let Some(next) = next {
            follow(&next, home, depth + 1, all);
        }
    }
}

#[test]
fn includes_lead_where_git_goes() {
    let home = tempfile::tempdir().unwrap();
    let path = |name: &str| home.path().join(name);
    fs::create_dir_all(path("repo/sub")).unwrap();
    let absolute = path("absolute");
    let first = format!(
        "[a]\nk=1\n[include]\npath = sub/next\npath = ~/mine\npath = {}\npath = gone\n[includeIf \"gitdir:/nowhere/\"]\npath = mine\n[a]\nk=9\n",
        absolute.display()
    );
    for (name, text) in [
        ("repo/config", first.as_str()),
        ("repo/sub/next", "[b]\nk=2\n[include]\npath = ../last\n"),
        ("repo/last", "[c]\nk=3\n"),
        ("mine", "[d]\nk=4\n"),
        ("absolute", "[e]\nk=5\n"),
    ] {
        fs::write(path(name), text).unwrap();
    }
    let mut all = Vec::new();
    follow(&path("repo/config"), home.path(), 0, &mut all);
    let file = path("repo/config");
    let out = git(home.path()).arg("config").arg("--file").arg(file).args(["--includes", "--list", "-z"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(listed(&all), String::from_utf8_lossy(&out.stdout));
}

#[test]
fn stands_hostile_files() {
    // A long name of a section is not kept once for each of its entries.
    for zero in ["", "\0"] {
        let long = format!("[a \"{}{zero}\"]\n{}", "x".repeat(1_000_000), "k\n".repeat(100_000));
        let entries = read(&long).entries;
        assert_eq!(entries.len(), 100_000);
        assert!(Arc::ptr_eq(&entries[0].section, &entries[99_999].section));
    }
    for part in ["[", "[a]", "\"", "\\", "k=\\\n", "#", "[a \"", "k=\""] {
        read(&part.repeat(200_000));
    }
    assert_eq!(read(&format!("[a]\nk={}", "x\\\n".repeat(200_000))).entries[0].value.as_ref().unwrap().len(), 200_000);
    // Every beginning of a file, which cuts headers, quotes and escapes in every place.
    for end in (0..=REPOSITORY.len()).filter(|end| REPOSITORY.is_char_boundary(*end)) {
        read(&REPOSITORY[..end]);
    }
}

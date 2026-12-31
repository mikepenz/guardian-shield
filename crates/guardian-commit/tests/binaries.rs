//! Files that Git only calls binary by a setting are read all the same, and all of them with one run of Git.

use guardian_commit::{Git, staged};
use std::{fs, path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn token() -> String {
    // A published example with a right checksum. The token itself was never real.
    format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17")
}

#[test]
fn text_marked_binary_is_checked_and_real_binaries_are_not() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    fs::write(dir.path().join(".gitattributes"), "*.dat binary\n").unwrap();
    for i in 0..5 {
        fs::write(dir.path().join(format!("clean{i}.dat")), format!("nothing to see in file {i}\n")).unwrap();
    }
    // The third and the sixth hold a secret.
    fs::write(dir.path().join("secret.dat"), format!("line\ntoken = {}\n", token())).unwrap();
    fs::write(dir.path().join("secret2.dat"), format!("{}\n", token())).unwrap();
    let mut real = format!("{}\n", token()).into_bytes();
    real.push(0);
    fs::write(dir.path().join("real.dat"), real).unwrap();
    fs::write(dir.path().join("big.dat"), vec![b'a'; 3 << 20]).unwrap();
    git(dir.path(), &["add", "-A"]);

    let check = staged(&Git::new(dir.path()), false, true).unwrap();
    let mut files: Vec<(&str, usize)> = check.findings.iter().map(|f| (f.file.as_str(), f.line)).collect();
    files.sort();
    assert_eq!(files, [("secret.dat", 2), ("secret2.dat", 1)], "{check:?}");
    assert!(check.findings.iter().all(|f| f.stop));
    assert_eq!(check.notes, ["Not looked at, because larger than 2 MB: 1 file."]);
}

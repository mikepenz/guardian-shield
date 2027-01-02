use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

/// Made up, and put together here so that no scanner takes this file for one that leaks.
fn fake(start: &str) -> String {
    format!("{start}{}", "Zq7Lm2Xv9Kp4Rt8Wn3Bc6Hd1".repeat(2))
}

fn write(home: &Path, file: &str, body: &str) {
    let path = home.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn ids(reach: &Reach) -> Vec<&str> {
    reach.items.iter().filter_map(|i| i.id.strip_prefix("reach:")).collect()
}

#[test]
fn a_bare_mac_has_only_what_every_mac_has() {
    let dir = tempfile::tempdir().unwrap();
    let reach = within_reach(dir.path(), &dir.path().join("system"), &[]);
    assert_eq!(ids(&reach), ["email", "keychain", "browsers", "rest"]);
    assert!(reach.items.iter().all(|i| i.place.is_none()));
    assert_eq!(reach.groups.iter().map(|g| g.rank).collect::<Vec<_>>(), [1, 7]);
}

/// Only whether they are there is looked at, so files that cannot be opened are listed too.
#[test]
fn sign_ins_are_found_without_opening_them() {
    let dir = tempfile::tempdir().unwrap();
    let (home, system) = (dir.path().join("home"), dir.path().join("system"));
    let files = [".config/gh/hosts.yml", ".ssh/id_ed25519", ".npmrc", ".kube/config", ".claude/x", ".electrum/x", ".pgpass"];
    for file in files {
        write(&home, file, "");
        fs::set_permissions(home.join(file), fs::Permissions::from_mode(0o000)).unwrap();
    }
    fs::create_dir_all(system.join("Applications/1Password.app")).unwrap();
    let reach = within_reach(&home, &system, &[]);
    let expected = [
        "email",
        "keychain",
        "password-manager",
        "browsers",
        "wallets",
        "npm",
        "github",
        "kubernetes",
        "ssh",
        "databases",
        "agents",
        "rest",
    ];
    assert_eq!(ids(&reach), expected);
    let ranks: Vec<u8> = reach.items.iter().map(|i| i.rank).collect();
    assert!(ranks.is_sorted(), "{ranks:?}");
}

#[test]
fn no_value_is_in_what_comes_out() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let values = [fake(concat!("np", "m_")), fake(concat!("gh", "p_")), fake(""), fake("pw-")];
    write(&home, ".npmrc", &format!("//registry.npmjs.org/:_authToken={}\n", values[0]));
    write(&home, ".zshrc", &format!("export GITHUB_TOKEN={}\nexport SERVICE_API_KEY={}\n", values[1], values[2]));
    write(&home, ".netrc", &format!("machine example.com login me password {}\n", values[3]));
    let reach = within_reach(&home, &dir.path().join("system"), &[]);
    let found: Vec<_> = reach.items.iter().filter(|i| i.line.is_some()).collect();
    assert!(found.len() >= 4, "{found:?}");
    let all = serde_json::to_string(&reach).unwrap() + &format!("{reach:?}");
    for value in &values {
        assert!(!all.contains(value.as_str()) && !all.contains(&value[value.len() - 12..]), "{all}");
    }
    // By what they open, not by where they lie.
    let rank = |key: &str| found.iter().find(|i| i.title.contains(key)).map(|i| i.rank);
    assert_eq!((rank("_authToken"), rank("GITHUB_TOKEN"), rank("SERVICE_API_KEY")), (Some(2), Some(3), Some(7)));
}

#[test]
fn every_entry_says_how_to_replace_it_and_where_to_look() {
    let mut seen = std::collections::HashSet::new();
    for e in entries() {
        assert!(seen.insert(e.id), "{}", e.id);
        assert!(!e.replace.is_empty() && !e.misuse.is_empty(), "{}", e.id);
        assert!(e.always || !e.home.is_empty() || !e.system.is_empty(), "{}", e.id);
        assert!(e.home.iter().chain(e.system).all(|p| !p.starts_with('/')), "{}", e.id);
    }
    assert!(ALL.iter().all(|s| !s.id().is_empty()));
}

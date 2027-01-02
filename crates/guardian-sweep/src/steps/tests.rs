use super::*;
use crate::{Hit, Level, Place, Startup};

fn report() -> Report {
    Report { at: 1, matched: true, hits: Vec::new(), traces: Vec::new(), checked: Default::default(), not_checked: Vec::new() }
}

fn trace(what: &'static str, place: &str, sure: bool) -> Trace {
    Trace {
        id: "monitor",
        name: "Monitor",
        seen: "never",
        what,
        place: place.into(),
        sure,
        in_project: false,
        startup: None,
        token_watcher: true,
        remote_access: false,
        steals: "nothing",
        sources: &[],
    }
}

fn commands(steps: &[Step]) -> Vec<&str> {
    steps.iter().flat_map(|s| &s.commands).map(String::as_str).collect()
}

fn ids(steps: &[Step]) -> Vec<&str> {
    steps.iter().map(|s| s.id).collect()
}

#[test]
fn nothing_found_has_no_steps_unless_the_person_says_so() {
    assert!(steps(&report(), false, false).is_empty());
    let all = steps(&report(), true, true);
    assert_eq!(ids(&all), ["know", "disconnect", "quit", "again", "secrets", "misuse", "erase"]);
    assert!(all[0].text.starts_with("Revoke tokens") && all.last().unwrap().title.starts_with("Erase the Mac"));
    assert!(steps(&report(), true, false).last().unwrap().title.starts_with("If you are not sure"));
}

#[test]
fn disabled_first_then_frozen_then_unloaded_then_moved() {
    let mut report = report();
    let plist = "/Users/me/Library/LaunchAgents/com.user.monitor.plist";
    let mut item = trace("file", plist, true);
    item.startup = Some(Startup { label: "com.user.monitor".into(), daemon: false, admin: false });
    report.traces = vec![item, trace("file", "/Users/me/.local/bin/monitor.sh", false), trace("running process", "42", false)];
    assert_eq!(
        commands(&steps(&report, false, false)),
        [
            "launchctl disable gui/$(id -u)/'com.user.monitor'",
            "ps -o command= -p 42",
            "kill -STOP 42",
            "kill -KILL 42",
            "launchctl bootout gui/$(id -u)/'com.user.monitor'",
            "mkdir -p -m 700 \"$HOME/guardian-hit-removed\"",
            "mv -n '/Users/me/Library/LaunchAgents/com.user.monitor.plist' \"$HOME/guardian-hit-removed\"/1-com.user.monitor.plist",
            "mv -n '/Users/me/.local/bin/monitor.sh' \"$HOME/guardian-hit-removed\"/2-monitor.sh",
        ]
    );
}

#[test]
fn a_name_alone_is_only_looked_at() {
    let mut report = report();
    let mut in_project = trace("file", "/Users/me/code/.claude/settings.json", false);
    in_project.in_project = true;
    report.traces = vec![trace("file", "/Users/me/.local/bin/monitor.sh", false), in_project, trace("running process", "42", false)];
    assert_eq!(commands(&steps(&report, false, false)), ["ps -o command= -p 42"]);
}

#[test]
fn copies_are_moved_and_nothing_is_deleted_or_revoked() {
    let mut report = report();
    let place = Place { path: "/Users/me/code/node_modules/bad".into(), cached: false, also: vec!["/Users/me/x.pth".into()] };
    report.hits = vec![Hit {
        pin: crate::Pin { ecosystem: "npm".into(), package: "bad".into(), version: "1".into() },
        advisory: "MAL-1".into(),
        level: Level::Installed,
        copies: vec![place],
        listed_in: Vec::new(),
    }];
    let all = steps(&report, false, false);
    assert_eq!(commands(&all).len(), 3);
    let text = format!("{all:?}");
    assert!(!["rm ", "logout", "npm token", "delete-"].iter().any(|bad| text.contains(bad)), "{text}");
}

/// The shell has to read back exactly the path, whatever is in it.
#[test]
fn a_hostile_name_stays_one_word() {
    let hostile = "/tmp/a'; echo no; '$(echo no) `echo no` \"b\" \\ c";
    let quoted = quoted(hostile).unwrap();
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(format!("printf %s {quoted}")).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), hostile);
    for changed in ["a?b", "a\nb", "a\u{fffd}", ""] {
        assert_eq!(super::quoted(changed), None, "{changed:?}");
    }
}

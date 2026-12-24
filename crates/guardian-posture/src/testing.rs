//! A Mac made of files and answers, for the tests of the checks.

use crate::{Group, Mac, Said, State, look};
use std::{fs, io};

fn silent(program: &str, _: &[&str]) -> io::Result<Said> {
    Err(io::Error::other(format!("{program} was asked")))
}

fn state(mac: Mac, group: Group, id: &str) -> (State, String) {
    let found = look(&mac, group).into_iter().find(|f| f.id == id).unwrap().outcome;
    assert_eq!(found.fix.is_empty(), matches!(found.state, State::Good | State::Unknown), "{id}: whatever is wrong can be fixed");
    (found.state, found.text)
}

/// The state of one check on a Mac with these files.
pub fn files(files: &[(&str, &str)], group: Group, id: &str) -> (State, String) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    state(Mac { root: dir.path().into(), ask: silent }, group, id)
}

/// The state of one check on a Mac whose programs answer like this.
pub fn answers(ask: fn(&str, &[&str]) -> io::Result<Said>, group: Group, id: &str) -> (State, String) {
    state(Mac { root: "/nowhere".into(), ask }, group, id)
}

//! A Mac made of files and answers, for the tests of the checks.

use crate::{Group, Mac, Said, State, look};
use std::{fs, io};

fn silent(program: &str, _: &[&str]) -> io::Result<Said> {
    Err(io::Error::other(format!("{program} was asked")))
}

fn state(mac: Mac, group: Group, id: &str) -> (State, String) {
    finding(&mac, group, id).unwrap()
}

fn finding(mac: &Mac, group: Group, id: &str) -> Option<(State, String)> {
    let found = look(mac, group).into_iter().find(|f| f.id == id)?.outcome;
    assert_eq!(found.fix.is_empty(), matches!(found.state, State::Good | State::Unknown), "{id}: whatever is wrong can be fixed");
    Some((found.state, found.text))
}

/// A person with a home folder in `me`, and programs in `bin`. A text that starts with `->` makes a link instead of a file.
pub struct Person(tempfile::TempDir);

impl Person {
    pub fn with(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            match text.strip_prefix("->") {
                Some(target) => std::os::unix::fs::symlink(target, path).unwrap(),
                None => fs::write(path, text).unwrap(),
            }
        }
        Self(dir)
    }

    pub fn mac(&self) -> Mac {
        Mac { root: self.0.path().into(), ask: silent, home: Some("/me".into()), programs: vec!["/bin".into()] }
    }

    /// `None` if the check does not apply.
    pub fn check(&self, id: &str) -> Option<(State, String)> {
        finding(&self.mac(), crate::TOOLS, id)
    }
}

/// The state of one check on a Mac with these files.
pub fn files(files: &[(&str, &str)], group: Group, id: &str) -> (State, String) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    state(Mac { root: dir.path().into(), ask: silent, home: None, programs: Vec::new() }, group, id)
}

/// The state of one check on a Mac whose programs answer like this.
pub fn answers(ask: fn(&str, &[&str]) -> io::Result<Said>, group: Group, id: &str) -> (State, String) {
    state(Mac { root: "/nowhere".into(), ask, home: None, programs: Vec::new() }, group, id)
}

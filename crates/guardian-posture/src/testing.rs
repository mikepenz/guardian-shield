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
        Mac {
            root: self.0.path().into(),
            ask: silent,
            home: Some("/me".into()),
            programs: vec!["/bin".into()],
            changed: Default::default(),
            wait: crate::USUAL_WAIT,
        }
    }

    /// `None` if the check does not apply.
    pub fn check(&self, id: &str) -> Option<(State, String)> {
        finding(&self.mac(), crate::TOOLS, id)
    }
}

/// Makes the changes that are offered for a check. The files that changed, once the check is good with them.
pub fn fixed(files: &[(&str, &str)], id: &str) -> Vec<(String, String)> {
    let person = Person::with(files);
    let mac = person.mac();
    let check = crate::TOOLS.checks.iter().find(|c| c.id() == id).unwrap();
    let changes = crate::edit::plan(&mac, *check).0;
    let mut all = Vec::new();
    for change in &changes {
        let file = mac.path(&change.file);
        assert_eq!(fs::read_to_string(&file).ok(), change.before);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, &change.after).unwrap();
        all.push((change.file.strip_prefix("/me").unwrap().display().to_string(), change.after.clone()));
    }
    assert!(all.is_empty() || person.check(id).unwrap().0 == State::Good, "{id}");
    all
}

/// The state of one check on a Mac with these files.
pub fn files(files: &[(&str, &str)], group: Group, id: &str) -> (State, String) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    state(
        Mac {
            root: dir.path().into(),
            ask: silent,
            home: None,
            programs: Vec::new(),
            changed: Default::default(),
            wait: crate::USUAL_WAIT,
        },
        group,
        id,
    )
}

/// The state of one check on a Mac whose programs answer like this.
pub fn answers(ask: fn(&str, &[&str]) -> io::Result<Said>, group: Group, id: &str) -> (State, String) {
    state(
        Mac { root: "/nowhere".into(), ask, home: None, programs: Vec::new(), changed: Default::default(), wait: crate::USUAL_WAIT },
        group,
        id,
    )
}

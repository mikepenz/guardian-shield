//! How well this Mac is set up. Only reads files, never runs a program or changes anything.
//!
//! Every check has a file of its own in `checks`. To add one, write that file and name it in `ALL`.

mod checks;
mod sudoers;

use serde::Serialize;
use std::{fs, io, path::{Path, PathBuf}};

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Good,
    /// Worth a change.
    Weak,
    /// Protection can be taken away without anyone noticing.
    Bad,
    /// Could not be found out. Never shown as good.
    Unknown,
}

/// What a check found, in words for people.
#[derive(Serialize, Debug)]
pub struct Outcome {
    pub state: State,
    pub text: String,
    /// What to do about it. Empty if nothing.
    pub fix: &'static str,
}

pub trait Check: Sync {
    /// Stable key.
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn why(&self) -> &'static str;
    fn run(&self, mac: &Mac) -> io::Result<Outcome>;
}

const ALL: &[&dyn Check] = &[&checks::sudo_password::SudoPassword, &checks::sudo_time::SudoTime, &checks::sudo_terminal::SudoTerminal, &checks::sudo_touch::SudoTouch];

/// Where the files are. Tests use a folder of their own.
pub struct Mac(PathBuf);

impl Mac {
    pub fn this() -> Self {
        Self("/".into())
    }
    fn path(&self, absolute: &Path) -> PathBuf {
        self.0.join(absolute.strip_prefix("/").unwrap_or(absolute))
    }
    /// `None` if there is no such file.
    fn read(&self, absolute: &str) -> io::Result<Option<String>> {
        match fs::read(self.path(Path::new(absolute))) {
            Ok(text) => Ok(Some(String::from_utf8_lossy(&text).into_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Finding {
    pub id: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    #[serde(flatten)]
    pub outcome: Outcome,
}

pub fn look(mac: &Mac) -> Vec<Finding> {
    let find = |c: &&dyn Check| Finding {
        id: c.id(),
        title: c.title(),
        why: c.why(),
        outcome: c.run(mac).unwrap_or_else(|e| Outcome { state: State::Unknown, text: format!("This could not be checked: {e}"), fix: "" }),
    };
    ALL.iter().map(find).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Mac made of files, and the state of one check on it.
    fn state(files: &[(&str, &str)], id: &str) -> (State, String) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let found = look(&Mac(dir.path().into())).into_iter().find(|f| f.id == id).unwrap().outcome;
        (found.state, found.text)
    }

    const PLAIN: &str = "Defaults env_reset\nroot ALL = (ALL) ALL\n%admin ALL = (ALL) ALL\n#includedir /private/etc/sudoers.d\n";

    fn with(extra: &str) -> Vec<(&'static str, String)> {
        vec![("etc/sudoers", PLAIN.into()), ("private/etc/sudoers.d/mine", extra.into())]
    }
    fn check(extra: &str, id: &str) -> (State, String) {
        let files = with(extra);
        state(&files.iter().map(|(p, t)| (*p, t.as_str())).collect::<Vec<_>>(), id)
    }

    #[test]
    fn finds_sudo_without_a_password() {
        let id = "sudo-password";
        for good in ["", "# me ALL = NOPASSWD: ALL", "root ALL = NOPASSWD: ALL", "me ALL = PASSWD: ALL"] {
            assert_eq!(check(good, id).0, State::Good, "{good}");
        }
        for bad in ["me ALL=(ALL) NOPASSWD: ALL", "%admin ALL = (ALL:ALL) \\\n NOPASSWD:SETENV: ALL", "me ALL = SETENV: NOPASSWD: /bin/ls, ALL", "Defaults !authenticate", "Defaults:me !authenticate"] {
            assert_eq!(check(bad, id).0, State::Bad, "{bad}");
        }
        let (found, text) = check("me ALL = NOPASSWD: /usr/bin/pfctl -d, /sbin/route, PASSWD: ALL", id);
        assert!(found == State::Weak && text.contains("/usr/bin/pfctl -d and 1 more"), "{text}");
    }

    #[test]
    fn finds_how_long_and_where_sudo_stays_open() {
        for (extra, wanted) in [("", State::Good), ("Defaults timestamp_timeout=0", State::Good), ("Defaults timestamp_timeout = 30", State::Weak), ("Defaults env_keep += \"A,B\", timestamp_timeout=-1", State::Bad), ("Defaults !timestamp_timeout", State::Good), ("Defaults:me timestamp_timeout=60", State::Weak), ("Defaults timestamp_timeout=soon", State::Unknown)] {
            assert_eq!(check(extra, "sudo-time").0, wanted, "{extra}");
        }
        for (extra, wanted) in [("", State::Good), ("Defaults timestamp_type=global", State::Weak), ("Defaults !tty_tickets", State::Weak), ("Defaults timestamp_type=global\nDefaults timestamp_type=tty", State::Good), ("Defaults timestamp_type=global, timestamp_timeout=0", State::Good)] {
            assert_eq!(check(extra, "sudo-terminal").0, wanted, "{extra}");
        }
    }

    #[test]
    fn finds_touch_id_for_sudo() {
        let main = ("etc/pam.d/sudo", "auth include sudo_local\nauth required pam_opendirectory.so\n");
        let id = "sudo-touch-id";
        assert_eq!(state(&[main], id).0, State::Weak);
        assert_eq!(state(&[main, ("etc/pam.d/sudo_local", "#auth sufficient pam_tid.so\n")], id).0, State::Weak);
        assert_eq!(state(&[main, ("etc/pam.d/sudo_local", "auth  sufficient  pam_tid.so\n")], id).0, State::Good);
        assert_eq!(state(&[("etc/pam.d/sudo", "auth required pam_opendirectory.so\n"), ("etc/pam.d/sudo_local", "auth sufficient pam_tid.so\n")], id).0, State::Weak, "nothing reads that file");
        assert_eq!(state(&[], id).0, State::Unknown);
    }

    #[test]
    fn says_so_when_it_cannot_tell() {
        assert_eq!(state(&[], "sudo-password").0, State::Unknown);
        assert_eq!(state(&[("etc/sudoers", "@include /etc/gone\n")], "sudo-password").0, State::Unknown);
        assert_eq!(state(&[("etc/sudoers", "@include /etc/sudoers\n")], "sudo-password").0, State::Unknown, "a circle");
        // sudo itself passes over such files in a folder.
        assert_eq!(state(&[("etc/sudoers", "@includedir sudoers.d\n"), ("etc/sudoers.d/a.bak", "me ALL = NOPASSWD: ALL"), ("etc/sudoers.d/b~", "me ALL = NOPASSWD: ALL")], "sudo-password").0, State::Good);
    }
}

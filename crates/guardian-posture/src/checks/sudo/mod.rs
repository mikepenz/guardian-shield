//! How `sudo` gives administrator rights.

mod password;
mod sudoers;
mod terminal;
mod time;
mod touch;

use crate::Group;

pub const GROUP: Group =
    Group { id: "sudo", checks: &[&password::SudoPassword, &time::SudoTime, &terminal::SudoTerminal, &touch::SudoTouch] };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{State, testing::files};

    const PLAIN: &str = "Defaults env_reset\nroot ALL = (ALL) ALL\n%admin ALL = (ALL) ALL\n#includedir /private/etc/sudoers.d\n";

    fn with(extra: &str) -> Vec<(&'static str, String)> {
        vec![("etc/sudoers", PLAIN.into()), ("private/etc/sudoers.d/mine", extra.into())]
    }
    fn check(extra: &str, id: &str) -> (State, String) {
        let all = with(extra);
        files(&all.iter().map(|(p, t)| (*p, t.as_str())).collect::<Vec<_>>(), GROUP, id)
    }

    #[test]
    fn finds_sudo_without_a_password() {
        let id = "sudo-password";
        for good in ["", "# me ALL = NOPASSWD: ALL", "root ALL = NOPASSWD: ALL", "me ALL = PASSWD: ALL"] {
            assert_eq!(check(good, id).0, State::Good, "{good}");
        }
        for bad in [
            "me ALL=(ALL) NOPASSWD: ALL",
            "%admin ALL = (ALL:ALL) \\\n NOPASSWD:SETENV: ALL",
            "me ALL = SETENV: NOPASSWD: /bin/ls, ALL",
            "Defaults !authenticate",
            "Defaults:me !authenticate",
        ] {
            assert_eq!(check(bad, id).0, State::Bad, "{bad}");
        }
        let (found, text) = check("me ALL = NOPASSWD: /usr/bin/pfctl -d, /sbin/route, PASSWD: ALL", id);
        assert!(found == State::Weak && text.contains("/usr/bin/pfctl -d and 1 more"), "{text}");
    }

    #[test]
    fn finds_how_long_and_where_sudo_stays_open() {
        for (extra, wanted) in [
            ("", State::Good),
            ("Defaults timestamp_timeout=0", State::Good),
            ("Defaults timestamp_timeout = 30", State::Weak),
            ("Defaults env_keep += \"A,B\", timestamp_timeout=-1", State::Bad),
            ("Defaults !timestamp_timeout", State::Good),
            ("Defaults:me timestamp_timeout=60", State::Weak),
            ("Defaults timestamp_timeout=soon", State::Unknown),
        ] {
            assert_eq!(check(extra, "sudo-time").0, wanted, "{extra}");
        }
        for (extra, wanted) in [
            ("", State::Good),
            ("Defaults timestamp_type=global", State::Weak),
            ("Defaults !tty_tickets", State::Weak),
            ("Defaults timestamp_type=global\nDefaults timestamp_type=tty", State::Good),
            ("Defaults timestamp_type=global, timestamp_timeout=0", State::Good),
        ] {
            assert_eq!(check(extra, "sudo-terminal").0, wanted, "{extra}");
        }
    }

    #[test]
    fn finds_touch_id_for_sudo() {
        let main = ("etc/pam.d/sudo", "auth include sudo_local\nauth required pam_opendirectory.so\n");
        let id = "sudo-touch-id";
        assert_eq!(files(&[main], GROUP, id).0, State::Weak);
        assert_eq!(files(&[main, ("etc/pam.d/sudo_local", "#auth sufficient pam_tid.so\n")], GROUP, id).0, State::Weak);
        assert_eq!(files(&[main, ("etc/pam.d/sudo_local", "auth  sufficient  pam_tid.so\n")], GROUP, id).0, State::Good);
        assert_eq!(
            files(
                &[("etc/pam.d/sudo", "auth required pam_opendirectory.so\n"), ("etc/pam.d/sudo_local", "auth sufficient pam_tid.so\n")],
                GROUP,
                id
            )
            .0,
            State::Weak,
            "nothing reads that file"
        );
        assert_eq!(files(&[], GROUP, id).0, State::Unknown);
    }

    #[test]
    fn says_so_when_it_cannot_tell() {
        assert_eq!(files(&[], GROUP, "sudo-password").0, State::Unknown);
        assert_eq!(files(&[("etc/sudoers", "@include /etc/gone\n")], GROUP, "sudo-password").0, State::Unknown);
        assert_eq!(files(&[("etc/sudoers", "@include /etc/sudoers\n")], GROUP, "sudo-password").0, State::Unknown, "a circle");
        // sudo itself passes over such files in a folder.
        assert_eq!(
            files(
                &[
                    ("etc/sudoers", "@includedir sudoers.d\n"),
                    ("etc/sudoers.d/a.bak", "me ALL = NOPASSWD: ALL"),
                    ("etc/sudoers.d/b~", "me ALL = NOPASSWD: ALL")
                ],
                GROUP,
                "sudo-password"
            )
            .0,
            State::Good
        );
    }
}

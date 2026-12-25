//! Settings of macOS that protect the whole Mac. Every user can read them.

mod disk;
mod firewall;
mod lock;
mod login;
mod programs;
mod remote;
mod system;
mod updates;

use crate::Group;

pub const GROUP: Group = Group {
    id: "mac",
    checks: &[
        &disk::Disk,
        &system::System,
        &programs::Programs,
        &updates::Updates,
        &lock::Lock,
        &login::Login,
        &firewall::Firewall,
        &remote::Remote,
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Said,
        State::{self, *},
        testing::answers,
    };
    use std::io;

    fn says(ok: bool, text: &str) -> io::Result<Said> {
        Ok(Said { ok, text: text.into() })
    }

    /// How a well set up Mac answers, as seen on macOS 27.
    fn good(program: &str, args: &[&str]) -> io::Result<Said> {
        match (program.rsplit('/').next().unwrap(), args) {
            ("fdesetup", _) => says(true, "FileVault is On."),
            ("csrutil", _) => says(true, "System Integrity Protection status: enabled."),
            ("spctl", _) => says(true, "assessments enabled"),
            ("socketfilterfw", _) => says(true, "Firewall is enabled. (State = 1)"),
            ("sysadminctl", _) => says(true, "2026-12-24 16:21:23.665 sysadminctl[1:2] screenLock delay is immediate"),
            ("defaults", [.., "autoLoginUser"]) => says(false, "The domain/default pair does not exist"),
            ("defaults", _) => says(true, "1"),
            ("launchctl", _) => says(false, "Could not find service"),
            _ => panic!("{program}"),
        }
    }
    fn wrong(program: &str, args: &[&str]) -> io::Result<Said> {
        match (program.rsplit('/').next().unwrap(), args) {
            ("fdesetup", _) => says(true, "FileVault is Off."),
            ("csrutil", _) => says(true, "System Integrity Protection status: disabled."),
            ("spctl", _) => says(false, "assessments disabled"),
            ("socketfilterfw", _) => says(true, "Firewall is disabled. (State = 0)"),
            ("sysadminctl", _) => says(true, "x sysadminctl[1:2] screenLock delay is 300 seconds"),
            ("defaults", [.., "autoLoginUser"]) => says(true, "me"),
            ("defaults", _) => says(true, "0"),
            ("launchctl", [_, "system/com.openssh.sshd"]) => says(true, "{ }"),
            ("launchctl", _) => says(false, ""),
            _ => panic!("{program}"),
        }
    }
    fn odd(_: &str, _: &[&str]) -> io::Result<Said> {
        says(false, "something new")
    }

    #[test]
    fn tells_a_good_mac_from_a_bad_one() {
        let expected: [(&str, State, &str); 8] = [
            ("mac-disk", Bad, "off"),
            ("mac-system", Bad, "off"),
            ("mac-programs", Bad, "off"),
            ("mac-updates", Bad, "security updates"),
            ("mac-lock", Weak, "5 minutes"),
            ("mac-login", Bad, "by itself"),
            ("mac-firewall", Weak, "off"),
            ("mac-remote", Weak, "remote login."),
        ];
        for (id, state, text) in expected {
            assert_eq!(answers(good, GROUP, id).0, Good, "{id}");
            let found = answers(wrong, GROUP, id);
            assert!(found.0 == state && found.1.contains(text), "{id}: {found:?}");
        }
        for id in ["mac-disk", "mac-system", "mac-programs", "mac-lock", "mac-firewall"] {
            assert_eq!(answers(odd, GROUP, id).0, Unknown, "{id}");
        }
    }
}

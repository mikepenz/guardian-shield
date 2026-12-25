//! Programs that may reach a registry host without a check, since they cannot work any other way.
//!
//! Each exception has a file of its own that says who, where and why. To add one, write that file and name it in `ALL`.
//! Nothing outside of this folder knows a single one of them.

mod android_emulator;

use crate::{
    peer::{self, Who},
    process,
};

const ALL: &[&Exception] = &[&android_emulator::EXCEPTION];

/// As narrow as possible: a few programs of one developer, and the hosts they need.
#[derive(Debug, PartialEq)]
pub struct Exception {
    /// For the log.
    name: &'static str,
    /// The Apple team that signed the programs, for use outside the App Store.
    team: &'static str,
    /// The programs, by file name and by the name in their signature, which have to be the same.
    programs: &'static [&'static str],
    hosts: &'static [&'static str],
}

impl Exception {
    /// The host to connect to, if this one is excepted. Always by this name, so that nothing else can be reached under it.
    pub fn host(&self, name: &str) -> Option<&'static str> {
        self.hosts.iter().copied().find(|h| *h == name)
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What a signature has to say, in Apple's language for it.
    fn rule(&self) -> String {
        let programs: Vec<_> = self.programs.iter().map(|p| format!("identifier \"{p}\"")).collect();
        // The field marks a certificate that Apple gives out for programs outside the App Store.
        format!(
            "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[subject.OU] = \"{}\" and ({})",
            self.team,
            programs.join(" or ")
        )
    }
}

/// The exception for a running program, whatever it connects to.
pub fn of(pid: i32, who: &Who) -> Option<&'static Exception> {
    let path = process::path(pid)?;
    let file = path.rsplit('/').next()?;
    // The name is quick to look up and rules out nearly everything. The signature decides.
    ALL.iter().copied().find(|e| e.programs.contains(&file) && peer::is_signed(who, &e.rule()))
}

/// Whether an exception takes care of a problem that was noted before. `tool` is the chain of programs, the last one asked.
pub fn settles(tool: &str, host: &str) -> bool {
    let program = tool.rsplit(" > ").next().unwrap_or_default();
    ALL.iter().any(|e| e.programs.contains(&program) && e.host(host).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_exception_is_complete_and_narrow() {
        for e in ALL {
            assert!(peer::can_read(&e.rule()), "{}: macOS understands the rule", e.name);
            assert!(!e.name.is_empty() && e.team.len() == 10 && !e.programs.is_empty() && !e.hosts.is_empty());
            for h in e.hosts {
                assert!(guardian_proxy::server::registry(h).is_some(), "{}: {h} is not checked anyway", e.name);
                assert!(settles(&format!("zsh > {}", e.programs[0]), h) && !settles(&format!("{} > npm", e.programs[0]), h));
            }
            assert!(e.host("registry.example").is_none());
        }
    }

    #[test]
    fn a_name_alone_is_not_enough() {
        let dir = tempfile::tempdir().unwrap();
        for e in ALL {
            let name = e.programs[0];
            let fake = dir.path().join(name);
            std::fs::copy("/bin/sleep", &fake).unwrap();
            // macOS does not start a copy of its own programs unless it is signed anew.
            assert!(
                std::process::Command::new("codesign").args(["-f", "-s", "-", "-i", name]).arg(&fake).output().unwrap().status.success()
            );
            let mut child = std::process::Command::new(&fake).arg("20").spawn().unwrap();
            let pid = child.id() as i32;
            let looks = process::path(pid).is_some_and(|p| p.ends_with(name))
                && peer::is_signed(&Who::by_pid(pid), &format!("identifier \"{name}\""));
            let accepted = of(pid, &Who::by_pid(pid));
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(looks, "it does look like {name}");
            assert_eq!(accepted, None, "but {} did not sign it", e.team);
        }
        assert_eq!(of(std::process::id() as i32, &Who::by_pid(std::process::id() as i32)), None);
    }
}

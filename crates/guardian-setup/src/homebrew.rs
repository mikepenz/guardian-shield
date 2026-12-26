//! What Homebrew is doing while it runs the removal of our cask.
//!
//! Homebrew runs the `uninstall` of a cask when the app is removed and also when it is upgraded or reinstalled: it
//! takes the old version out and puts the new one in. Removing the service on an upgrade would delete the history and
//! approvals in /Library/GuardianShield and the certificate trust, and the settings of the tools, only for the app to
//! have to set it all up again. An upgrade replaces the app; the app brings the service and the extension up to date
//! itself. So the cask asks `guardian service remove if-uninstalling`, which removes only for a real removal.

use std::process::Command;

/// What Homebrew is running.
#[derive(Debug, PartialEq, Eq)]
pub enum Run {
    /// `brew uninstall`, `remove`, `rm` or `zap`.
    Removing,
    /// Another command, such as `upgrade` or `reinstall`.
    Other(String),
    /// No Homebrew above this program, or not a command that we can read.
    Unknown,
}

/// The commands that take a cask away for good.
const REMOVING: [&str; 4] = ["uninstall", "remove", "rm", "zap"];

/// What the command lines of the programs above this one, nearest first, say Homebrew is doing.
pub fn read(commands: &[String]) -> Run {
    for line in commands {
        let mut words = line.split_whitespace();
        if words.by_ref().find(|w| w.rsplit('/').next().is_some_and(|name| name == "brew.rb" || name == "brew")).is_none() {
            continue;
        }
        // Flags such as `--debug` can come before the command.
        if let Some(verb) = words.find(|w| !w.starts_with('-')) {
            return if REMOVING.contains(&verb) { Run::Removing } else { Run::Other(verb.to_owned()) };
        }
    }
    Run::Unknown
}

/// The command lines of the programs above this one, nearest first.
pub fn above() -> Vec<String> {
    let mut found = Vec::new();
    // SAFETY: this call has no conditions.
    let mut pid = unsafe { libc::getppid() };
    // A few levels are enough: sudo, Homebrew's Ruby, its shell.
    for _ in 0..12 {
        if pid <= 1 {
            break;
        }
        let Ok(out) = Command::new("/bin/ps").args(["-o", "ppid=,command=", "-p", &pid.to_string()]).output() else { break };
        let text = String::from_utf8_lossy(&out.stdout);
        let Some((parent, command)) = text.trim().split_once(char::is_whitespace) else { break };
        found.push(command.trim().to_owned());
        match parent.trim().parse() {
            Ok(p) => pid = p,
            Err(_) => break,
        }
    }
    found
}

pub fn running() -> Run {
    read(&above())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &[&str]) -> Vec<String> {
        l.iter().map(|l| (*l).to_owned()).collect()
    }

    const RUBY: &str = "/opt/homebrew/Library/Homebrew/vendor/portable-ruby/4.0.3/bin/ruby -W1 --disable=gems,did_you_mean,rubyopt -r/opt/homebrew/Library/Homebrew/standalone/init.rb /opt/homebrew/Library/Homebrew/brew.rb";

    #[test]
    fn removing_the_cask_is_a_removal() {
        for verb in [
            "uninstall --cask guardian-shield",
            "remove guardian-shield",
            "rm --cask mikepenz/tap/guardian-shield",
            "zap --cask guardian-shield",
        ] {
            assert_eq!(
                read(&lines(&["/usr/bin/sudo -E -- /app/guardian service remove if-uninstalling", &format!("{RUBY} {verb}")])),
                Run::Removing,
                "{verb}"
            );
        }
    }

    #[test]
    fn an_upgrade_or_reinstall_is_not() {
        for (verb, name) in [
            ("upgrade", "upgrade"),
            ("upgrade --cask --greedy", "upgrade"),
            ("reinstall --cask guardian-shield", "reinstall"),
            ("install --cask --force guardian-shield", "install"),
            ("--debug upgrade", "upgrade"),
            ("-v upgrade guardian-shield", "upgrade"),
        ] {
            assert_eq!(read(&lines(&[&format!("{RUBY} {verb}")])), Run::Other(name.into()), "{verb}");
        }
    }

    #[test]
    fn the_shell_script_of_brew_counts_too() {
        assert_eq!(read(&lines(&["/bin/bash /opt/homebrew/bin/brew uninstall --cask guardian-shield"])), Run::Removing);
        assert_eq!(read(&lines(&["/bin/bash /opt/homebrew/bin/brew upgrade"])), Run::Other("upgrade".into()));
    }

    #[test]
    fn what_we_cannot_read_is_unknown() {
        assert_eq!(read(&[]), Run::Unknown);
        assert_eq!(read(&lines(&["-zsh", "/usr/bin/login -pf mike"])), Run::Unknown);
        // Homebrew without a command.
        assert_eq!(read(&lines(&[RUBY])), Run::Unknown);
        // Something that only has "brew" in its name is not Homebrew.
        assert_eq!(read(&lines(&["/usr/local/bin/brewery uninstall"])), Run::Unknown);
    }

    #[test]
    fn the_nearest_homebrew_decides() {
        assert_eq!(
            read(&lines(&[&format!("{RUBY} upgrade"), "/bin/bash /opt/homebrew/bin/brew uninstall x"])),
            Run::Other("upgrade".into())
        );
    }
}

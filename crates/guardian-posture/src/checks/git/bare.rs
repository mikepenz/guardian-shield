//! A bare repository is a folder with what is otherwise inside `.git`. A clone or an archive can bring one along in a
//! subfolder, and Git takes its settings, which can name programs, as soon as a command runs in there.

use super::{last, older, personal, read, systems};
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use guardian_format::{PROFILES, exported};
use std::{io, path::PathBuf};

pub struct BareRepositories;

const KEY: &str = "safe.barerepository";
const COMMAND: &str = "git config --global safe.bareRepository explicit";

/// A profile that sends Git in a terminal to another settings file than the usual ones.
fn elsewhere(mac: &Mac) -> io::Result<bool> {
    for profile in PROFILES {
        let text = mac.read_home(profile)?.unwrap_or_default();
        if exported(&text, "GIT_CONFIG_GLOBAL").is_some_and(|v| !v.is_empty()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether Git refuses bare repositories that it was not told of.
fn explicit(mac: &Mac) -> io::Result<bool> {
    let strange = || io::Error::other("safe.bareRepository has a value that Git does not know");
    match last(&personal(mac)?, KEY) {
        Some("explicit") => Ok(true),
        Some("all") => Ok(false),
        Some(_) => Err(strange()),
        // Each Git reads the file of its own system, so all of them have to say it.
        None => {
            let files = systems(mac);
            for file in &files {
                if last(&read(mac, [PathBuf::from(file)])?, KEY) != Some("explicit") {
                    return Ok(false);
                }
            }
            Ok(!files.is_empty())
        }
    }
}

impl Check for BareRepositories {
    fn id(&self) -> &'static str {
        "git-bare"
    }
    fn title(&self) -> &'static str {
        "Repositories hidden in a folder"
    }
    fn why(&self) -> &'static str {
        "A project you clone or unpack can hold a bare repository in a subfolder. Git then runs the programs that its settings name when a command runs in there, which the prompt of a shell or an editor does on its own."
    }
    fn caveat(&self) -> &'static str {
        "Git commands in a bare repository of your own then need --git-dir. Tools that keep bare copies can fail: Composer where it clones a repository, and Bun before 1.4.4 with Git dependencies."
    }
    fn applies(&self, mac: &Mac) -> bool {
        mac.home.is_some() && (!systems(mac).is_empty() || super::OWN.iter().any(|f| mac.has(f)))
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        if elsewhere(mac)? {
            return Outcome::unknown(
                "A shell profile sets GIT_CONFIG_GLOBAL, so Git in a terminal reads another settings file, which is not looked at.",
            );
        }
        if explicit(mac)? {
            return Outcome::good("Git works with a bare repository only when you name it (safe.bareRepository).");
        }
        let older = older::found(mac);
        let fix = if older.is_empty() {
            format!("Run `{COMMAND}`.")
        } else {
            format!(
                "First update or remove {}: with this setting, fetching packages can fail there. Then run `{COMMAND}`.",
                older.join(", ")
            )
        };
        Outcome::weak("Git works with a bare repository that it finds in any folder (safe.bareRepository).", fix)
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        if !older::found(mac).is_empty() {
            return Vec::new();
        }
        // The one that `git config --global` writes to.
        let file = if !mac.has(".gitconfig") && mac.has(".config/git/config") { ".config/git/config" } else { ".gitconfig" };
        vec![Edit { file, form: Form::Git("safe"), name: "bareRepository", value: Some("explicit".into()) }]
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mac, Said, State::*, look, testing::Person};
    use std::io;

    const BREW: &str = "opt/homebrew/bin/git";

    #[test]
    fn finds_whether_git_takes_any_bare_repository() {
        let (explicit, all) = ("[safe]\n\tbareRepository = explicit\n", "[safe]\n\tbarerepository = all\n");
        for (files, wanted) in [
            (vec![("me/.gitconfig", "")], Weak),
            (vec![("me/.gitconfig", explicit)], Good),
            (vec![("me/.config/git/config", explicit)], Good),
            (vec![("me/.config/git/config", explicit), ("me/.gitconfig", all)], Weak),
            (vec![("me/.gitconfig", "[safe]\n\tbareRepository = Explicit\n")], Unknown),
            (vec![(BREW, ""), ("opt/homebrew/etc/gitconfig", explicit)], Good),
            // The Git of Apple does not read that one.
            (vec![(BREW, ""), ("Library/Developer/CommandLineTools/usr/bin/git", ""), ("opt/homebrew/etc/gitconfig", explicit)], Weak),
            (vec![(BREW, ""), ("opt/homebrew/etc/gitconfig", explicit), ("me/.gitconfig", all)], Weak),
            (vec![("me/.gitconfig", explicit), ("me/.zshrc", "export GIT_CONFIG_GLOBAL=~/x\n")], Unknown),
        ] {
            assert_eq!(Person::with(&files).check("git-bare").unwrap().0, wanted, "{files:?}");
        }
    }

    fn clt_26(program: &str, _: &[&str]) -> io::Result<Said> {
        assert_eq!(program, "/usr/sbin/pkgutil");
        Ok(Said { ok: true, text: "package-id: x\nversion: 26.4.0.0.1\nvolume: /".into() })
    }

    fn clt_27(_: &str, _: &[&str]) -> io::Result<Said> {
        Ok(Said { ok: true, text: "version: 27.0.0.0.1".into() })
    }

    #[test]
    fn offers_no_fix_while_a_tool_would_fail_with_it() {
        let xcode = |v: &str| format!("<plist><dict>\n<key>CFBundleShortVersionString</key>\n\t<string>{v}</string>\n</dict></plist>");
        let (old, new) = (xcode("26.3"), xcode("27.0"));
        let plist = "Applications/Xcode.app/Contents/version.plist";
        let found = |files: &[(&str, &str)], ask: fn(&str, &[&str]) -> io::Result<Said>| {
            let mut all = vec![("me/.gitconfig", "")];
            all.extend(files);
            let me = Person::with(&all);
            let found = look(&Mac { ask, ..me.mac() }, super::super::GROUP).remove(0);
            (found.changes.len(), found.outcome.fix.into_owned())
        };
        let swiftpm = ("Library/Developer/CommandLineTools/usr/bin/swift-package", "");
        let go = |v: &'static str| [("usr/local/go/bin/go", ""), ("usr/local/go/VERSION", v)];
        for (files, ask, named) in [
            (vec![(plist, new.as_str()), swiftpm], clt_27 as fn(&str, &[&str]) -> _, None),
            (go("go1.24.0\ntime 2025").to_vec(), clt_27, None),
            (vec![(plist, old.as_str())], clt_27, Some("Xcode 26")),
            (vec![("me/Applications/Xcode-beta.app/Contents/version.plist", old.as_str())], clt_27, Some("Xcode 26")),
            (vec![(plist, "bplist00")], clt_27, Some("an Xcode whose version could not be read")),
            (vec![swiftpm], clt_26, Some("Command Line Tools 26")),
            (go("go1.23.12").to_vec(), clt_27, Some("Go 1.23")),
            (vec![("bin/go", "a shim")], clt_27, Some("a Go whose version could not be read")),
            (vec![("bin/carthage", "")], clt_27, Some("Carthage")),
        ] {
            let (changes, fix) = found(&files, ask);
            match named {
                Some(tool) => assert!(changes == 0 && fix.contains(&format!("remove {tool}:")), "{files:?}: {fix}"),
                None => assert!(changes == 1 && fix.starts_with("Run `git config"), "{files:?}: {fix}"),
            }
        }
        // The one that is chosen, wherever it is.
        let chosen = [("var/db/xcode_select_link", "->../../Developer.app/Contents/Developer"), ("Developer.app/Contents/Developer/x", "")];
        let (_, fix) = found(&[chosen[0], chosen[1], ("Developer.app/Contents/version.plist", &old)], clt_27);
        assert!(fix.contains("Xcode 26"), "{fix}");
    }
}

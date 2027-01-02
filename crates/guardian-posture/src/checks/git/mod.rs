//! Git, as far as it matters for folders that others wrote. Reads its settings files as Git does and never starts it.
//! Variables of a running terminal and settings of single repositories are not looked at.
//!
//! Texts name settings and tools, never other content of a file, since those files can hold passwords.

mod bare;
mod older;

use crate::{Group, Mac};
use guardian_format::gitconfig::{self, Entry};
use std::{io, path::Path};

pub const GROUP: Group = Group { id: "git", checks: &[&bare::BareRepositories] };

/// The settings files of a person, in the order in which Git reads them.
const OWN: [&str; 2] = [".config/git/config", ".gitconfig"];
/// A Git that may be installed besides the one of Apple, and the settings file of the system that it reads.
const OTHERS: [(&str, &str); 2] =
    [("/opt/homebrew/bin/git", "/opt/homebrew/etc/gitconfig"), ("/usr/local/bin/git", "/usr/local/etc/gitconfig")];
/// Git's own limits are in depth. Settings are never spread over this many files.
const FILES: u32 = 32;
/// Settings files are written by hand, so they stay far below this.
const MOST: u64 = 1 << 20;

/// Adds what this file sets, and what the files set that it includes in any case. A condition for an include names a
/// repository or a branch, and Git reads the settings that protect against repositories without either.
fn gather(mac: &Mac, file: &Path, left: &mut u32, into: &mut Vec<Entry>) -> io::Result<()> {
    let Some(text) = mac.read_most(file, MOST)? else { return Ok(()) };
    *left = left.checked_sub(1).ok_or_else(|| io::Error::other("the settings of Git include too many files"))?;
    let config = gitconfig::read(&text);
    if config.error.is_some() {
        return Err(io::Error::other("a settings file of Git has a line that Git cannot read"));
    }
    for entry in config.entries {
        match entry.include().filter(|i| i.condition.is_none()) {
            Some(include) => {
                let home = mac.home.as_deref().unwrap_or(Path::new("/"));
                let next = include.file(file, home).ok_or_else(|| io::Error::other("Git includes a file that cannot be found here"))?;
                gather(mac, &next, left, into)?;
            }
            None => into.push(entry),
        }
    }
    Ok(())
}

fn read(mac: &Mac, files: impl IntoIterator<Item = std::path::PathBuf>) -> io::Result<Vec<Entry>> {
    let (mut all, mut left) = (Vec::new(), FILES);
    for file in files {
        gather(mac, &file, &mut left, &mut all)?;
    }
    Ok(all)
}

/// What a person has set for all repositories.
fn personal(mac: &Mac) -> io::Result<Vec<Entry>> {
    read(mac, OWN.iter().filter_map(|f| mac.home(f)))
}

/// The value that counts, which is the last one. `None` if the name is not set.
fn last<'a>(entries: &'a [Entry], key: &str) -> Option<&'a str> {
    entries.iter().rev().find(|e| e.key() == key).map(|e| e.value.as_deref().unwrap_or_default())
}

/// What a person has set for this key, such as `http.proxy`, for tools that read the settings of Git.
pub fn setting(mac: &Mac, key: &str) -> io::Result<Option<String>> {
    Ok(last(&personal(mac)?, key).map(str::to_owned))
}

/// The settings files of the system, one for each Git that is installed.
fn systems(mac: &Mac) -> Vec<&'static str> {
    let apple = older::apple_git(mac).then_some("/etc/gitconfig");
    let others = OTHERS.into_iter().filter(|(program, _)| mac.path(Path::new(program)).exists()).map(|(_, file)| file);
    apple.into_iter().chain(others).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        State::*,
        look,
        testing::{Person, fixed},
    };

    const CLT: &str = "Library/Developer/CommandLineTools/usr/bin/git";

    #[test]
    fn looks_only_where_git_is() {
        assert!(look(&Mac::this(), GROUP).is_empty(), "no home folder");
        assert!(look(&Person::with(&[]).mac(), GROUP).is_empty());
        for file in [CLT, "opt/homebrew/bin/git", "Applications/Xcode.app/Contents/version.plist", "me/.gitconfig"] {
            assert_eq!(look(&Person::with(&[(file, "")]).mac(), GROUP).len(), 1, "{file}");
        }
    }

    #[test]
    fn a_fix_that_is_offered_works() {
        let (main, xdg) = (".gitconfig", ".config/git/config");
        let block = "# Guardian Shield commit check: start\n[hook \"guardian-shield\"]\n\tevent = pre-commit\n# end\n";
        let added = "[safe]\n\tbareRepository = explicit\n";
        for (file, before, after) in [
            (main, "", Some(added.to_owned())),
            (main, block, Some(format!("{block}{added}"))),
            (xdg, "[user]\n\tname = a", Some(format!("[user]\n\tname = a\n{added}"))),
            (main, "[safe]\n\tbareRepository = all\n[a]\n", Some("[safe]\n\tbareRepository = explicit\n[a]\n".to_owned())),
            (
                main,
                "[safe]\n\tdirectory = /a\n[a]\n\tb = c\n",
                Some("[safe]\n\tdirectory = /a\n\tbareRepository = explicit\n[a]\n\tb = c\n".to_owned()),
            ),
            // A line that cannot be replaced on its own stays.
            (main, "[safe] bareRepository = all\n", None),
            // Nor is anything written to a file that Git cannot read.
            (main, "[safe\n", None),
        ] {
            let home = format!("me/{file}");
            let mut files = vec![("opt/homebrew/bin/git", "")];
            if !before.is_empty() {
                files.push((&home, before));
            }
            let wanted: Vec<_> = after.map(|a| (file.to_owned(), a)).into_iter().collect();
            assert_eq!(fixed(&files, "git-bare"), wanted, "{before:?}");
        }
    }

    #[test]
    fn follows_includes_that_always_count() {
        let explicit = "[safe]\n\tbareRepository = explicit\n";
        for (main, other, wanted) in [
            ("[include]\n\tpath = more\n", explicit, Good),
            ("[include]\n\tpath = ~/more\n", explicit, Good),
            ("[include]\n\tpath = /me/more\n", explicit, Good),
            ("[includeIf \"gitdir:**\"]\n\tpath = more\n", explicit, Weak),
            ("[safe]\n\tbareRepository = explicit\n[include]\n\tpath = more\n", "[safe]\n\tbareRepository = all\n", Weak),
            ("[include]\n\tpath = more\n", "[include]\n\tpath = .gitconfig\n", Unknown),
            ("[include]\n\tpath = ~someone/x\n", "", Unknown),
            ("[include]\n\tpath = gone\n", "", Weak),
        ] {
            let me = Person::with(&[("me/.gitconfig", main), ("me/more", other)]);
            assert_eq!(me.check("git-bare").unwrap().0, wanted, "{main} {other}");
        }
    }

    #[test]
    fn never_repeats_what_could_be_a_password() {
        let text = "[url \"https://me:SECRET@h.test/\"]\n\tinsteadOf = SECRET\n[http]\n\tproxy = http://SECRET:SECRET@p.test\n\
                    [safe]\n\tbareRepository = SECRET\n[include]\n\tpath = more\n";
        for more in ["", "[safe]\n\tbareRepository = all\n", "SECRET SECRET\n"] {
            let me = Person::with(&[("me/.gitconfig", text), ("me/more", more)]);
            let found = look(&me.mac(), GROUP);
            assert_eq!(found.len(), GROUP.checks.len());
            let all = format!("{found:?}");
            assert!(!all.contains("SECRET"), "{all}");
        }
        let me = Person::with(&[("me/.gitconfig", "[safe]\n\tbareRepository = SECRET\n")]);
        let found = look(&me.mac(), GROUP);
        assert!(!format!("{found:?}").contains("SECRET"), "{found:?}");
    }
}

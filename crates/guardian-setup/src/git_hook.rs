//! Adds the check for secrets before commits to the settings of Git, as one marked block in the file of the person.
//! Git 2.54 and newer run a hook set up like this next to those of each repository, so no repository changes.

use crate::{block::Block, read, write};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const BLOCK: Block = Block {
    start: "# Guardian Shield commit check: start (stops commits that contain secrets)",
    end: "# Guardian Shield commit check: end",
};
/// In the block when the file exists only for it, so it goes away with it.
const MADE: &str = "# This file was made for these lines.";
const STRICT: &str = "[hook \"guardian-shield-strict\"]";
/// In the command before commits, when it warns about secrets by their name.
const NAMED: &str = " commit-check --named;";
/// The first version of Git that runs hooks from its settings.
const NEEDED: (u32, u32) = (2, 54);

/// Where Git looks for the settings of the person.
#[derive(Debug, Default)]
pub struct Places {
    pub home: PathBuf,
    /// `GIT_CONFIG_GLOBAL`, which takes the place of the other two files.
    pub global: Option<PathBuf>,
    /// `XDG_CONFIG_HOME`
    pub xdg: Option<PathBuf>,
}

impl Places {
    /// From our own variables. The app does not get those of the shell, so plain settings in its profiles count too.
    pub fn of(home: &Path) -> Self {
        let get = |name: &str| env::var_os(name).map(PathBuf::from).or_else(|| in_profiles(home, name)).filter(|p| p.is_absolute());
        Self { home: home.to_owned(), global: get("GIT_CONFIG_GLOBAL"), xdg: get("XDG_CONFIG_HOME") }
    }

    fn other(&self) -> PathBuf {
        self.xdg.clone().unwrap_or_else(|| self.home.join(".config")).join("git/config")
    }

    /// The file that our block goes into.
    fn target(&self) -> PathBuf {
        if let Some(global) = &self.global {
            return global.clone();
        }
        let main = self.home.join(".gitconfig");
        if !main.exists() && self.other().exists() { self.other() } else { main }
    }

    /// Every file that may hold our block.
    fn all(&self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = self.global.iter().cloned().collect();
        all.extend([self.home.join(".gitconfig"), self.other(), self.home.join(".config/git/config")]);
        all.sort();
        all.dedup();
        all
    }
}

/// The last `export NAME=value` of the usual shell profiles, with the home folder filled in.
fn in_profiles(home: &Path, name: &str) -> Option<PathBuf> {
    let mut found = None;
    for profile in [".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"] {
        let Ok(Some(text)) = read(&home.join(profile)) else { continue };
        for line in text.lines() {
            let line = line.trim().strip_prefix("export ").unwrap_or(line.trim());
            let Some(value) = line.strip_prefix(name).and_then(|l| l.strip_prefix('=')) else { continue };
            let value = value.trim().trim_matches(['"', '\'']);
            let below = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|p| value.strip_prefix(p));
            found = Some(below.map_or_else(|| PathBuf::from(value), |rest| home.join(rest)));
        }
    }
    found
}

/// What can be turned on besides the check itself, each on its own.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Extras {
    /// Also stops commits that skip hooks.
    pub strict: bool,
    /// Also warns about passwords and keys that only their name gives away.
    pub named: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Off,
    /// `current` is false when the lines are of an older version.
    On {
        extras: Extras,
        current: bool,
    },
    /// Changing the file could break it. Says why.
    Conflict(String),
}

/// A command for Git's settings. It ends well whenever the check itself cannot run, so nobody is locked out of
/// committing: only the answer "secrets found" (3) stops anything.
fn command(folder: &Path, strict: bool, named: bool) -> String {
    let guardian = folder.join("bin/guardian");
    let guardian = guardian.display();
    let (only, argument, missing) = if strict {
        // Told of every change of a branch, so it stays quiet where the other one has already spoken.
        (r#"[ "$1" = prepared ] || return 0; "#, " refs", "")
    } else {
        ("", if named { " --named" } else { "" }, "echo 'Guardian Shield is missing, so this commit was not checked for secrets.' >&2; ")
    };
    let shell = format!(
        r#"f() {{ {only}g='{guardian}'; [ -x "$g" ] || {{ {missing}return 0; }}; "$g" commit-check{argument}; s=$?; [ $s = 3 ] && return 1; [ $s = 0 ] || echo 'Guardian Shield could not check this commit for secrets.' >&2; return 0; }}; f"#
    );
    format!("\"{}\"", shell.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What goes into the file, between the marks.
fn lines(folder: &Path, extras: Extras) -> Vec<String> {
    let mut lines = vec![
        "[hook \"guardian-shield\"]".to_owned(),
        "\tevent = pre-commit".to_owned(),
        format!("\tcommand = {}", command(folder, false, extras.named)),
    ];
    if extras.strict {
        // It only stops, so it has no use for what only warns.
        lines.extend([
            STRICT.to_owned(),
            "\tevent = reference-transaction".to_owned(),
            format!("\tcommand = {}", command(folder, true, false)),
        ]);
    }
    lines
}

/// The file and the lines that turning it on adds to it, to be shown before.
pub fn preview(places: &Places, folder: &Path, extras: Extras) -> (PathBuf, Vec<String>) {
    let mut all = vec![BLOCK.start.to_owned()];
    all.extend(lines(folder, extras));
    all.push(BLOCK.end.to_owned());
    (places.target(), all)
}

/// Why lines cannot be added to this file.
fn unsafe_to_add(file: &Path) -> Option<String> {
    let name = file.display();
    let linked = fs::symlink_metadata(file).is_ok_and(|m| m.is_symlink());
    match fs::metadata(file) {
        Err(_) if linked => Some(format!("{name} is a link that leads nowhere.")),
        Ok(m) if !m.is_file() => Some(format!("{name} is not a file, so Git's settings cannot be changed.")),
        _ => match read(file) {
            Err(_) => Some(format!("{name} cannot be read.")),
            // The next line would become part of this one.
            Ok(Some(text)) if text.trim_end_matches(['\n', '\r']).ends_with('\\') => {
                Some(format!("{name} ends in the middle of a setting."))
            }
            Ok(_) => None,
        },
    }
}

pub fn state(places: &Places, folder: &Path) -> State {
    for file in places.all() {
        let Ok(Some(text)) = read(&file) else { continue };
        let Some(own) = BLOCK.remove(&text) else {
            return State::Conflict(format!("Only a part of our lines is left in {}. Remove it by hand.", file.display()));
        };
        if own != text {
            let extras = Extras { strict: text.contains(STRICT), named: text.contains(NAMED) };
            return State::On { extras, current: text.contains(&lines(folder, extras).join("\n")) };
        }
    }
    unsafe_to_add(&places.target()).map_or(State::Off, State::Conflict)
}

/// Takes our lines out again. Returns the changed files.
pub fn remove(places: &Places) -> io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for file in places.all() {
        let Ok(Some(text)) = read(&file) else { continue };
        let own = BLOCK.remove(&text).ok_or_else(|| io::Error::other(format!("the block in {} is damaged", file.display())))?;
        if own == text {
            continue;
        }
        if own.is_empty() && text.contains(MADE) && !fs::symlink_metadata(&file)?.is_symlink() {
            fs::remove_file(&file)?
        } else {
            write(&file, &own)?
        }
        changed.push(file);
    }
    Ok(changed)
}

/// Turns the check on, or changes what is on with it.
pub fn add(places: &Places, folder: &Path, extras: Extras) -> io::Result<()> {
    if let State::Conflict(why) = state(places, folder) {
        return Err(io::Error::other(why));
    }
    remove(places)?;
    let file = places.target();
    if let Some(why) = unsafe_to_add(&file) {
        return Err(io::Error::other(why));
    }
    let text = read(&file)?;
    let mut lines = lines(folder, extras);
    if text.is_none() {
        lines.insert(0, MADE.to_owned());
    }
    write(&file, &BLOCK.add(&text.unwrap_or_default(), &lines, false))
}

/// A Git that is installed, and whether it runs the check.
#[derive(Debug, PartialEq)]
pub struct Installed {
    pub path: PathBuf,
    pub version: String,
    pub covered: bool,
}

fn installed(path: PathBuf, told: &str) -> Option<Installed> {
    let version = told.trim().strip_prefix("git version ")?.to_owned();
    let mut numbers = version.split(['.', ' ']).map(str::parse);
    let (Some(Ok(major)), Some(Ok(minor))) = (numbers.next(), numbers.next()) else { return None };
    Some(Installed { path, covered: (major, minor) >= NEEDED, version })
}

/// The usual places. `/usr/bin/git` is left out, since it only starts one of Apple's and asks to install them if there
/// is none.
pub fn gits() -> Vec<Installed> {
    const PLACES: [&str; 4] = [
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
        "/Library/Developer/CommandLineTools/usr/bin/git",
        "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
    ];
    PLACES
        .iter()
        .filter(|p| Path::new(p).exists())
        .filter_map(|p| installed(p.into(), &String::from_utf8_lossy(&Command::new(p).arg("--version").output().ok()?.stdout)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Extras = Extras { strict: false, named: false };
    const STRICTER: Extras = Extras { strict: true, named: false };

    fn places(home: &Path) -> Places {
        Places { home: home.to_owned(), ..Places::default() }
    }

    #[test]
    fn taking_it_out_leaves_every_file_as_it_was() {
        for before in ["", "[user]\n\tname = a\n", "[user]\n\tname = a", "# only a comment\r\n"] {
            let home = tempfile::tempdir().unwrap();
            let (places, folder, file) = (places(home.path()), Path::new("/t"), home.path().join(".gitconfig"));
            fs::write(&file, before).unwrap();
            assert_eq!(state(&places, folder), State::Off);
            add(&places, folder, PLAIN).unwrap();
            assert_eq!(state(&places, folder), State::On { extras: PLAIN, current: true });
            assert!(fs::read_to_string(&file).unwrap().starts_with(before));
            add(&places, folder, STRICTER).unwrap();
            assert_eq!(state(&places, folder), State::On { extras: STRICTER, current: true });
            assert_eq!(state(&places, Path::new("/elsewhere")), State::On { extras: STRICTER, current: false });
            assert_eq!(remove(&places).unwrap(), std::slice::from_ref(&file));
            assert_eq!(fs::read_to_string(&file).unwrap(), before, "{before:?}");
        }
    }

    #[test]
    fn each_switch_is_told_apart_and_lines_from_before_stay_current() {
        let home = tempfile::tempdir().unwrap();
        let (places, folder) = (places(home.path()), Path::new("/t"));
        for strict in [false, true] {
            for named in [false, true] {
                let extras = Extras { strict, named };
                add(&places, folder, extras).unwrap();
                assert_eq!(state(&places, folder), State::On { extras, current: true });
                let (_, lines) = preview(&places, folder, extras);
                // Only the check before the commit warns by name.
                assert_eq!(lines.iter().filter(|l| l.contains("--named")).count(), usize::from(named));
                assert!(!lines.iter().any(|l| l.contains("refs --named")));
            }
        }
        // As written before there was anything to warn about by name.
        let before = r#"command = "f() { g='/t/bin/guardian'; [ -x \"$g\" ] || { echo 'Guardian Shield is missing, so this commit was not checked for secrets.' >&2; return 0; }; \"$g\" commit-check; s=$?; [ $s = 3 ] && return 1; [ $s = 0 ] || echo 'Guardian Shield could not check this commit for secrets.' >&2; return 0; }; f""#;
        assert_eq!(preview(&places, folder, PLAIN).1[3].trim_start(), before);
    }

    #[test]
    fn a_file_made_for_it_goes_with_it_and_a_linked_one_stays_linked() {
        let home = tempfile::tempdir().unwrap();
        let (places, file) = (places(home.path()), home.path().join(".gitconfig"));
        add(&places, Path::new("/t"), PLAIN).unwrap();
        assert!(file.exists());
        add(&places, Path::new("/t"), STRICTER).unwrap();
        remove(&places).unwrap();
        assert!(!file.exists());
        fs::write(home.path().join("kept"), "[a]\n\tb = c\n").unwrap();
        std::os::unix::fs::symlink(home.path().join("kept"), &file).unwrap();
        add(&places, Path::new("/t"), PLAIN).unwrap();
        assert!(fs::symlink_metadata(&file).unwrap().is_symlink());
        assert!(fs::read_to_string(home.path().join("kept")).unwrap().contains(BLOCK.start));
        remove(&places).unwrap();
        assert_eq!(fs::read_to_string(home.path().join("kept")).unwrap(), "[a]\n\tb = c\n");
    }

    #[test]
    fn writes_where_git_reads() {
        let home = tempfile::tempdir().unwrap();
        let mut places = places(home.path());
        assert_eq!(places.target(), home.path().join(".gitconfig"));
        fs::create_dir_all(home.path().join(".config/git")).unwrap();
        fs::write(home.path().join(".config/git/config"), "").unwrap();
        assert_eq!(places.target(), home.path().join(".config/git/config"));
        fs::write(home.path().join(".zshrc"), "export GIT_CONFIG_GLOBAL=\"$HOME/dots/git\"\nXDG_CONFIG_HOME=~/conf\n").unwrap();
        assert_eq!(in_profiles(home.path(), "XDG_CONFIG_HOME"), Some(home.path().join("conf")));
        places.global = in_profiles(home.path(), "GIT_CONFIG_GLOBAL");
        add(&places, Path::new("/t"), PLAIN).unwrap();
        assert!(home.path().join("dots/git").exists());
        assert_eq!(fs::read_to_string(home.path().join(".config/git/config")).unwrap(), "");
        remove(&places).unwrap();
        assert!(!home.path().join("dots/git").exists());
    }

    #[test]
    fn leaves_files_alone_that_it_could_break() {
        let home = tempfile::tempdir().unwrap();
        let (places, file) = (places(home.path()), home.path().join(".gitconfig"));
        for text in [format!("{}\n[a]\n", BLOCK.start), "[a]\n\tb = c \\\n".to_owned()] {
            fs::write(&file, &text).unwrap();
            assert!(matches!(state(&places, Path::new("/t")), State::Conflict(_)));
            assert!(add(&places, Path::new("/t"), PLAIN).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(home.path().join("gone"), &file).unwrap();
        assert!(matches!(state(&places, Path::new("/t")), State::Conflict(_)));
    }

    #[test]
    fn only_new_enough_versions_run_it() {
        let covered = |told| installed("/git".into(), told).map(|g| g.covered);
        assert_eq!(covered("git version 2.54.0 (Apple Git-157)\n"), Some(true));
        assert_eq!(covered("git version 2.39.5 (Apple Git-154)\n"), Some(false));
        assert_eq!(covered("git version 3.0.1\n"), Some(true));
        assert_eq!(covered("something else"), None);
    }
}

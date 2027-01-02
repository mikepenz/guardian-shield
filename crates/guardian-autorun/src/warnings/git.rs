//! The settings of a repository come with whoever wrote the folder, as a repository that was downloaded as an archive
//! brings its `.git` along. So does a repository that lies inside another one, which a clone brings.

use super::Seen;
use crate::{
    entry::{Command, Scope},
    shell,
};
use std::path::{Component, Path, PathBuf};

/// Where programs lie that a person installs. A repository cannot put anything there.
const INSTALLED: &[&str] = &[
    "/usr/bin/",
    "/usr/libexec/",
    "/usr/local/bin/",
    "/usr/local/Cellar/",
    "/usr/local/opt/",
    "/opt/homebrew/",
    "/Applications/",
    "/Library/Developer/",
    "/nix/store/",
];

/// Without `.` and `..`, as far as it can be told from the text.
fn plain(path: &Path) -> PathBuf {
    path.components().fold(PathBuf::new(), |mut all, part| {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(all.pop()),
            part => all.push(part),
        }
        all
    })
}

fn outside(seen: &Seen, path: &str) -> bool {
    let path = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|s| path.strip_prefix(s)).map(|below| seen.home.join(below));
    let path = match path {
        Some(path) => path,
        None => PathBuf::from(path_of(seen)),
    };
    let path = plain(&seen.entry.folder.join(path));
    !path.starts_with(seen.within) && !path.starts_with(&seen.entry.folder) && !INSTALLED.iter().any(|i| path.starts_with(i))
}

/// The path that is asked about: the folder of the hooks, or the program of the command.
fn path_of<'a>(seen: &'a Seen) -> &'a str {
    match &seen.entry.command {
        Command::Value(path) => path,
        _ => seen.commands.iter().flatten().find_map(|s| shell::call(s).map(|c| c.program)).unwrap_or_default(),
    }
}

/// More than one program with its arguments.
fn shell_syntax(line: &str) -> bool {
    let pipelines = shell::parse(line);
    let simple = pipelines.iter().flatten().any(|s| !s.substitutions.is_empty() || !s.writes.is_empty());
    let code = pipelines.iter().flatten().filter_map(shell::call).any(|c| !c.inline.is_empty());
    pipelines.len() > 1 || pipelines.iter().any(|p| p.len() > 1) || simple || code
}

pub fn look(seen: &Seen) -> Option<&'static str> {
    let entry = seen.entry;
    // The person's own settings may run what they like.
    if entry.source != "git" || entry.scope == Scope::Home {
        return None;
    }
    let name = entry.name.as_deref();
    let include = name.is_some_and(|n| n.starts_with("include"));
    if entry.scope == Scope::Embedded && !include {
        return Some("This repository lies inside another one, and Git runs this when it is used in that folder.");
    }
    match (name?, &entry.command) {
        ("core.sshcommand", Command::Shell(line)) if line.to_ascii_lowercase().contains("proxycommand") => {
            Some("The repository's own settings make Git connect through a command.")
        }
        ("core.hookspath", Command::Value(path)) => {
            outside(seen, path).then_some("The repository's own settings take its hooks from outside the repository.")
        }
        (_, Command::Shell(line)) if shell_syntax(line) => {
            Some("The repository's own settings have Git run a command of more than one part.")
        }
        (_, Command::Shell(_)) => {
            let path = path_of(seen);
            let with_folders = path.starts_with(['/', '~', '$']) || path.split('/').any(|part| part == "..");
            (with_folders && outside(seen, path)).then_some("The repository's own settings have Git run a program from outside it.")
        }
        _ => None,
    }
}

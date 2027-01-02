//! What a new terminal runs: the profiles of the shells and what they read in. Most of it is ordinary, so only what a
//! rule warns about is told.

use crate::{
    entry::{Command, Entry, Scope, Trigger},
    files, shell,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const PROFILES: &[&str] = &[
    ".zshenv",
    ".zprofile",
    ".zshrc",
    ".zlogin",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".bashrc",
    ".bash_aliases",
    ".config/fish/config.fish",
    ".config/direnv/direnvrc",
];
/// Every file in it is read by fish.
const FISH_FOLDER: &str = ".config/fish/conf.d";
const DEPTH: usize = 5;
const MOST_FILES: usize = 200;
/// Lines of one file that are looked at.
const MOST_LINES: usize = 20_000;

/// The profiles and the files they read in, with what was read.
pub fn files(home: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let conf = fs::read_dir(home.join(FISH_FOLDER)).into_iter().flatten().filter_map(Result::ok).map(|e| e.path());
    let mut wanted: Vec<(PathBuf, usize)> = PROFILES.iter().map(|p| home.join(p)).chain(conf).map(|p| (p, 0)).collect();
    wanted.reverse();
    while let Some((path, depth)) = wanted.pop() {
        if found.len() == MOST_FILES || !seen.insert(fs::canonicalize(&path).unwrap_or_else(|_| path.clone())) {
            continue;
        }
        // The person's own files may link anywhere.
        let Ok(Some(text)) = files::settings(&path, Path::new("/")) else { continue };
        if depth < DEPTH {
            wanted.extend(sourced(&text, home).into_iter().rev().map(|p| (p, depth + 1)));
        }
        found.push((path, text));
    }
    found
}

/// The files that a profile reads in, as far as their names can be told without a shell.
fn sourced(text: &str, home: &Path) -> Vec<PathBuf> {
    let lines = lines(text);
    let commands = lines.iter().flat_map(|(_, line)| shell::all(line));
    let named = commands.flatten().filter_map(|simple| {
        let call = shell::call(&simple)?;
        let word = matches!(call.name, "source" | ".").then(|| call.args.first())??;
        let below = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|start| word.strip_prefix(start));
        let path = match below {
            Some(below) => home.join(below),
            None => PathBuf::from(word),
        };
        (path.is_absolute() && !word.contains(['*', '`'])).then_some(path)
    });
    named.collect()
}

/// The lines as a shell takes them, with the number of the first: one that ends in `\`, `|` or `&&` goes on.
fn lines(text: &str) -> Vec<(usize, String)> {
    let mut all: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (at, line) in text.lines().take(MOST_LINES).enumerate() {
        let trimmed = line.trim_end();
        let goes_on = !trimmed.trim_start().starts_with('#') && ["\\", "|", "&&"].iter().any(|end| trimmed.ends_with(end));
        match all.last_mut().filter(|_| open) {
            // The limit keeps a file of such lines from becoming one that is gone through again and again.
            Some((_, whole)) if whole.len() < 16 << 10 => {
                whole.push('\n');
                whole.push_str(line);
            }
            _ => all.push((at + 1, line.to_owned())),
        }
        open = goes_on;
    }
    all
}

/// An entry for every line that does something.
pub fn read(path: &Path, text: &str, home: &Path) -> Vec<Entry> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let doing = lines(text).into_iter().filter(|(_, line)| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    doing
        .map(|(line, written)| Entry {
            source: "shell",
            trigger: Trigger::Terminal,
            file: path.to_owned(),
            line,
            title: format!("line of {name}"),
            command: Command::Shell(written.trim().to_owned()),
            written,
            folder: home.to_owned(),
            name: None,
            scope: Scope::Home,
        })
        .collect()
}

//! Husky sets `core.hooksPath` to `.husky/_`, where a file for every hook only calls a helper, which then runs the file of
//! the same name in `.husky`. Those are what a person writes and what runs.

use super::{Found, Repository, hooks};
use std::{fs, path::Path};

/// Whether a hook of `_` does nothing but call the helper.
fn only_calls_helper(file: &Path) -> bool {
    let small = fs::symlink_metadata(file).is_ok_and(|m| m.is_file() && m.len() < 200);
    let text = if small { fs::read_to_string(file).unwrap_or_default() } else { String::new() };
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.next().is_some_and(|l| l == ". \"$(dirname \"$0\")/h\"" || l == ". \"${0%/*}/h\"") && lines.next().is_none()
}

/// `false` if the folder is not one of Husky, and then nothing is added.
pub fn find(repository: &Repository, folder: &Path, found: &mut Vec<Found>) -> bool {
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    let Some(husky) = folder.parent().filter(|p| named(folder, "_") && named(p, ".husky")) else { return false };
    let base = &repository.work;
    let helper = folder.join("h");
    if helper.is_file() {
        found.push(hooks::hook(repository, &helper, base, "Husky's helper, which each of its hooks runs".into(), Some("sh")));
    }
    for (name, file, executable) in hooks::named(folder) {
        if executable && !only_calls_helper(&file) {
            found.push(hooks::hook(repository, &file, base, format!("Git hook {name}"), None));
        }
    }
    for (name, file, _) in hooks::named(husky) {
        found.push(hooks::hook(repository, &file, base, format!("Husky hook {name}"), Some("sh")));
    }
    true
}

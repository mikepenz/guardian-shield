//! The hook files that Git runs: those of the repository, and those of the folder that `core.hooksPath` names.

use super::{Found, Repository, Seen, config::Settings, entry, husky};
use crate::{Unread, entry::Command, files::Project};
use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

/// The names by which Git runs a file. Any other file in such a folder is not run by it.
pub const NAMES: &[&str] = &[
    "applypatch-msg",
    "commit-msg",
    "fsmonitor-watchman",
    "p4-changelist",
    "p4-post-changelist",
    "p4-pre-submit",
    "p4-prepare-changelist",
    "post-applypatch",
    "post-checkout",
    "post-commit",
    "post-index-change",
    "post-merge",
    "post-receive",
    "post-rewrite",
    "post-update",
    "pre-applypatch",
    "pre-auto-gc",
    "pre-commit",
    "pre-merge-commit",
    "pre-push",
    "pre-rebase",
    "pre-receive",
    "prepare-commit-msg",
    "proc-receive",
    "push-to-checkout",
    "reference-transaction",
    "sendemail-validate",
    "update",
];

/// The files of a folder that have the name of a hook, by that name. macOS does not tell case apart.
pub fn named(folder: &Path) -> Vec<(&'static str, PathBuf, bool)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let hook = NAMES.iter().find(|n| name.eq_ignore_ascii_case(n))?;
            let meta = fs::metadata(e.path()).ok().filter(|m| !m.is_dir())?;
            Some((*hook, e.path(), meta.permissions().mode() & 0o111 != 0))
        })
        .collect();
    found.sort();
    found
}

/// A hook file as an entry that runs it, from `base`, which is also how far its links may lead.
pub fn hook(repository: &Repository, file: &Path, base: &Path, title: String, with: Option<&str>) -> Found {
    // Written from the repository, so that where the repository itself lies does not count against it.
    let word = match file.strip_prefix(base) {
        Ok(below) => below.to_string_lossy().into_owned(),
        Err(_) => file.to_string_lossy().into_owned(),
    };
    let words = with.map(str::to_owned).into_iter().chain([word]).collect();
    let mut entry = entry(repository, file, 1, title, Command::Program(words));
    entry.folder = base.to_owned();
    (Project { folder: base.to_owned(), within: base.to_owned() }, entry, Vec::new())
}

/// Where `core.hooksPath` leads. Git takes a relative one from the top of the files.
pub fn folder(repository: &Repository, path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(below) => home.join(below),
        None => repository.work.join(path),
    }
}

/// The hooks of a folder that counts for every repository.
pub fn shared(repository: &Repository, at: &Path, seen: &mut Seen, found: &mut Vec<Found>, unread: &mut Vec<Unread>) {
    let real = fs::canonicalize(at).unwrap_or_else(|_| at.to_owned());
    if !seen.first(&real) {
        return;
    }
    let base = real.parent().unwrap_or(&real);
    for (name, file, _) in named(&real).into_iter().filter(|(_, _, executable)| *executable) {
        let (mut project, entry, warnings) = hook(repository, &file, base, format!("Git hook {name} of every repository"), None);
        project.within = repository.within().to_owned();
        found.push((project, entry, warnings));
    }
    if fs::read_dir(&real).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
        unread.push(Unread { file: real, why: "The folder of hooks may not be read.".into() });
    }
}

pub fn find(repository: &Repository, settings: &Settings, home: &Path, seen: &mut Seen, found: &mut Vec<Found>, unread: &mut Vec<Unread>) {
    let own = repository.common.join("hooks");
    let set = settings.hooks.as_deref().map(|path| folder(repository, path, home));
    // The repository's own are listed also when another folder is set, as removing one line brings them back.
    for (at, set_by_path) in std::iter::once((own, false)).chain(set.map(|at| (at, true))) {
        let real = fs::canonicalize(&at).unwrap_or_else(|_| at.clone());
        if !seen.first(&real) {
            continue;
        }
        if set_by_path && husky::find(repository, &real, found) {
            continue;
        }
        let base = if real.starts_with(&repository.work) { &repository.work } else { repository.main() };
        for (name, file, executable) in named(&real) {
            if !executable {
                continue;
            }
            found.push(hook(repository, &file, base, format!("Git hook {name}"), None));
        }
        if fs::read_dir(&real).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
            unread.push(Unread { file: real, why: "The folder of hooks may not be read.".into() });
        }
    }
}

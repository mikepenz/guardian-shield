//! The settings of a repository, with the files they include.

use super::{Found, Repository, Seen, entry, keys, keys::Key};
use crate::{
    MOST_ENTRIES, Unread,
    entry::Command,
    files::{self, Project, Refused},
    warnings::unreadable,
};
use guardian_format::gitconfig;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Files that include files, this deep.
const DEPTH: usize = 5;

/// What the settings say that the search for hooks needs.
#[derive(Default)]
pub struct Settings {
    /// The last `core.hooksPath`.
    pub hooks: Option<String>,
}

struct Reader<'a> {
    repository: &'a Repository,
    home: &'a Path,
    seen: &'a mut Seen,
    found: &'a mut Vec<Found>,
    unread: &'a mut Vec<Unread>,
    settings: Settings,
}

impl Reader<'_> {
    fn project(&self) -> Project {
        Project { folder: self.repository.work.clone(), within: self.repository.within().to_owned() }
    }

    fn file(&mut self, path: &Path, condition: Option<&str>, depth: usize) {
        // Each file once, also when it includes itself.
        if !self.seen.first(&fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())) {
            return;
        }
        let bytes = match files::load(path, files::SCRIPT, self.repository.within()) {
            Ok(Some(loaded)) if loaded.size <= files::SCRIPT => loaded.bytes,
            Ok(None) => return,
            Ok(Some(loaded)) => return self.refused(path, Refused::Large { bytes: loaded.bytes, all: false }),
            Err(refused) => return self.refused(path, refused),
        };
        // As Git does: any bytes are taken.
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let config = gitconfig::read(&text);
        if let Some(line) = config.error {
            self.unread.push(Unread { file: path.to_owned(), why: format!("Git gives up at line {line}.") });
        }
        let mut told = 0;
        for setting in &config.entries {
            let include = setting.include();
            let key = keys::of(setting);
            if include.is_none() && key.is_none() {
                continue;
            }
            told += 1;
            if told > MOST_ENTRIES {
                let (entry, warning) = unreadable::too_many("git", path);
                self.found.push((self.project(), entry, vec![warning]));
                return;
            }
            let when = setting.section.subsection.as_deref().filter(|_| setting.section.name == "includeif");
            let condition = when.or(condition);
            let name = setting.key();
            let (title, command) = match (&include, key) {
                (Some(include), _) => ("includes another file of settings".to_owned(), Command::Value(include.path.to_owned())),
                (None, Some(Key::Command(line))) => (name.clone(), Command::Shell(line.to_owned())),
                (None, Some(Key::HooksPath(folder))) => {
                    self.settings.hooks = Some(folder.to_owned());
                    (name.clone(), Command::Value(folder.to_owned()))
                }
                (None, Some(Key::Switch(value))) => (name.clone(), Command::Value(value.to_owned())),
                (None, None) => continue,
            };
            let title = match condition {
                Some(condition) => format!("Git setting {title}, if {condition}"),
                None => format!("Git setting {title}"),
            };
            let mut entry = entry(self.repository, path, setting.line, title, command);
            entry.name = Some(name);
            entry.written = lines.get(setting.line.saturating_sub(1)).copied().unwrap_or_default().to_owned();
            self.found.push((self.project(), entry, Vec::new()));

            if let Some(include) = include
                && depth < DEPTH
                && let Some(file) = include.file(path, self.home)
            {
                self.file(&file, include.condition.or(condition), depth + 1);
            }
        }
    }

    fn refused(&mut self, path: &Path, refused: Refused) {
        if let Some((entry, warning)) = unreadable::refused("git", path, &refused) {
            self.found.push((self.project(), entry, vec![warning]));
        }
        self.unread.push(Unread { file: path.to_owned(), why: refused.to_string() });
    }
}

pub fn read(repository: &Repository, home: &Path, seen: &mut Seen, found: &mut Vec<Found>, unread: &mut Vec<Unread>) -> Settings {
    // What a worktree shares with the others is read for the first of them, and its hooks folder is needed for each.
    let shared: PathBuf = repository.common.join("config");
    let hooks = shared_hooks_path(&shared, repository);
    let mut reader = Reader { repository, home, seen, found, unread, settings: Settings { hooks } };
    reader.file(&shared, None, 0);
    reader.file(&repository.gitdir.join("config.worktree"), None, 0);
    reader.settings
}

/// The settings of these files, as one.
pub fn read_files(
    repository: &Repository,
    files: &[PathBuf],
    home: &Path,
    seen: &mut Seen,
    found: &mut Vec<Found>,
    unread: &mut Vec<Unread>,
) -> Settings {
    let mut reader = Reader { repository, home, seen, found, unread, settings: Settings::default() };
    files.iter().for_each(|file| reader.file(file, None, 0));
    reader.settings
}

/// `core.hooksPath` as the file itself says it, for a worktree whose shared file was read before.
fn shared_hooks_path(file: &Path, repository: &Repository) -> Option<String> {
    let loaded = files::load(file, files::SETTINGS, repository.within()).ok()??;
    let config = gitconfig::read(&String::from_utf8_lossy(&loaded.bytes));
    config.entries.iter().rev().find_map(|e| match keys::of(e) {
        Some(Key::HooksPath(folder)) => Some(folder.to_owned()),
        _ => None,
    })
}

//! Goes through the folders of projects. Links to folders are not followed.

use crate::{Unread, sources::git::is_bare as layout_is_bare};
use std::{
    fs::{self, FileType},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Folders below one that was given.
const DEPTH: usize = 12;
const MOST: usize = 200_000;
/// Folders inside that cannot be read, which are told.
const MOST_UNREAD: usize = 20;
/// Files that one pattern may match in one folder.
const MOST_MATCHES: usize = 500;
/// Downloaded or built: nobody opens these as a project.
const SKIPPED: &[&str] = &["node_modules", "target", "build", "dist", "vendor", "Pods", "DerivedData", "venv", "__pycache__"];
/// Hidden folders of tools that keep large trees of their own.
const HIDDEN: &[&str] = &[".git", ".venv", ".gradle", ".next", ".build", ".cargo", ".Trash"];

pub struct Folder {
    pub path: PathBuf,
    /// The nearest folder at or above this one that holds `.git`.
    pub repository: Option<Arc<Path>>,
    /// What is in it. macOS does not tell case apart, so names are compared without it.
    pub entries: Vec<(String, FileType)>,
}

impl Folder {
    /// How far links may lead from here.
    pub fn boundary(&self) -> &Path {
        self.repository.as_deref().unwrap_or(&self.path)
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
    }
}

pub struct Walked {
    pub folders: usize,
    pub cut_short: bool,
}

/// The folders without those that are inside another one of them.
pub fn apart(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = folders.iter().map(|f| fs::canonicalize(f).unwrap_or_else(|_| f.clone())).collect();
    all.sort();
    all.dedup_by(|inner, outer| inner.starts_with(outer));
    all
}

fn entries(folder: &Path) -> io::Result<Vec<(String, FileType)>> {
    let mut all: Vec<(String, FileType)> = fs::read_dir(folder)?
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?)))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(all)
}

/// The repository that a folder is in, looking upwards. A home folder can be one, for the settings that are kept in it,
/// but what lies in it is not one project.
pub fn above(folder: &Path, home: &Path) -> Option<Arc<Path>> {
    let below_home = folder.ancestors().skip(1).take_while(|f| *f != home);
    below_home.into_iter().find(|f| fs::symlink_metadata(f.join(".git")).is_ok()).map(Arc::from)
}

pub fn walk(root: &Path, home: &Path, unread: &mut Vec<Unread>, mut visit: impl FnMut(&Folder, &mut Vec<Unread>)) -> Walked {
    let mut walked = Walked { folders: 0, cut_short: false };
    let mut open = vec![(root.to_owned(), 0, above(root, home))];
    let mut untold = 0;
    while let Some((path, depth, repository)) = open.pop() {
        if walked.folders == MOST {
            walked.cut_short = true;
            break;
        }
        let entries = match entries(&path) {
            Ok(entries) => entries,
            Err(e) => {
                // A long list of them would hide the rest.
                if untold < MOST_UNREAD {
                    unread.push(Unread { file: path, why: e.to_string() });
                }
                untold += 1;
                continue;
            }
        };
        walked.folders += 1;
        let mut folder = Folder { path, repository, entries };
        if folder.has(".git") {
            folder.repository = Some(Arc::from(folder.path.as_path()));
        }
        visit(&folder, unread);
        if depth == DEPTH {
            continue;
        }
        // What Git keeps in a repository without files holds no projects.
        let git: &[&str] = if layout_is_bare(&folder) { &["objects", "refs", "logs"] } else { &[] };
        // Backwards, so that they are taken in order.
        for (name, kind) in folder.entries.iter().rev() {
            if kind.is_dir() && !SKIPPED.iter().chain(HIDDEN).chain(git).any(|s| name.eq_ignore_ascii_case(s)) {
                open.push((folder.path.join(name), depth + 1, folder.repository.clone()));
            }
        }
    }
    walked
}

/// Whether a name fits a part of a pattern, in which one `*` stands for any text.
fn fits(name: &str, part: &str) -> bool {
    match part.split_once('*') {
        None => name.eq_ignore_ascii_case(part),
        Some((start, end)) => {
            let bytes = name.as_bytes();
            bytes.len() >= start.len() + end.len()
                && bytes[..start.len()].eq_ignore_ascii_case(start.as_bytes())
                && bytes[bytes.len() - end.len()..].eq_ignore_ascii_case(end.as_bytes())
        }
    }
}

/// The files below a folder that a pattern such as `.claude/agents/*.md` names.
pub fn matching(folder: &Folder, pattern: &str) -> Vec<PathBuf> {
    let mut parts = pattern.split('/');
    let first = parts.next().unwrap_or_default();
    // Most folders have none of these, which the list of entries tells without asking again.
    let mut found: Vec<PathBuf> =
        folder.entries.iter().filter(|(name, _)| fits(name, first)).map(|(name, _)| folder.path.join(name)).collect();
    for part in parts {
        found = step(found, part);
    }
    found
}

/// What fits one part of a pattern in these folders.
fn step(folders: Vec<PathBuf>, part: &str) -> Vec<PathBuf> {
    let found = folders.into_iter().flat_map(|path| {
        let names = entries(&path).unwrap_or_default().into_iter().map(|(name, _)| name);
        names.filter(|name| fits(name, part)).map(move |name| path.join(name)).collect::<Vec<_>>()
    });
    found.take(MOST_MATCHES).collect()
}

/// The same as `matching`, below any folder. Only the folders before a `*` are listed.
pub fn below(base: &Path, pattern: &str) -> Vec<PathBuf> {
    pattern.split('/').fold(vec![base.to_owned()], |found, part| match part.contains('*') {
        true => step(found, part),
        false => found.into_iter().map(|path| path.join(part)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_patterns_without_case() {
        for (name, part, wanted) in [
            (".VSCode", ".vscode", true),
            ("a.code-workspace", "*.code-workspace", true),
            ("code-workspace", "*.code-workspace", false),
            ("x", "*", true),
            ("é.md", "*.md", true),
            ("a.mdx", "*.md", false),
        ] {
            assert_eq!(fits(name, part), wanted, "{name} {part}");
        }
    }

    #[test]
    fn folders_inside_others_are_left_out() {
        let all = apart(&["/x/a/b", "/x/a", "/x/ab", "/x/a"].map(PathBuf::from));
        assert_eq!(all, ["/x/a", "/x/ab"].map(PathBuf::from));
    }
}

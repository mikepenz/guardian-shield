//! Reading, with limits, and finding files in project folders.

use crate::Unread;
use std::{
    fs,
    io::{self, Read as _},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

pub const MAX_SIZE: u64 = 1 << 20;
/// For files that only grow, such as histories.
pub const MAX_LOG: u64 = 32 << 20;
/// Folders below a project folder.
const MAX_DEPTH: usize = 6;
/// Downloaded or built, not written by the user.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    "vendor",
    "Pods",
    "DerivedData",
    ".git",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".next",
    ".build",
    ".cargo",
];

pub struct Text {
    pub text: String,
    pub others_can_read: bool,
}

/// `None` if there is no such file. The error says why it could not be read.
pub fn read(file: &Path, limit: u64) -> Result<Option<Text>, String> {
    let meta = match fs::metadata(file) {
        Ok(meta) => meta,
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    // Opening a pipe would wait forever.
    if !meta.is_file() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    fs::File::open(file).and_then(|f| f.take(limit + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("Larger than {} MiB.", limit >> 20));
    }
    if bytes.contains(&0) {
        return Err("Not a text file, or in an encoding other than UTF-8.".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
    Ok(Some(Text { text, others_can_read: meta.permissions().mode() & 0o077 != 0 }))
}

/// The entries of a folder. None if there is no folder.
fn entries(folder: &Path, unread: &mut Vec<Unread>) -> Vec<fs::DirEntry> {
    match fs::read_dir(folder).and_then(Iterator::collect) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                unread.push(Unread { file: folder.into(), why: e.to_string() });
            }
            Vec::new()
        }
    }
}

pub fn in_folder(folder: &Path, unread: &mut Vec<Unread>) -> Vec<PathBuf> {
    let mut files: Vec<_> = entries(folder, unread).iter().map(fs::DirEntry::path).collect();
    files.sort();
    files
}

pub struct Walked {
    pub files: Vec<PathBuf>,
    /// The folders that hold a `.git` folder.
    pub repositories: Vec<PathBuf>,
}

/// The wanted files and the repositories below the folders. Links are not followed, so nothing outside is reached.
pub fn walk(folders: &[PathBuf], wanted: impl Fn(&str) -> bool, unread: &mut Vec<Unread>) -> Walked {
    let (mut found, mut repositories) = (Vec::new(), Vec::new());
    let mut open: Vec<(PathBuf, usize)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    while let Some((folder, depth)) = open.pop() {
        for entry in entries(&folder, unread) {
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else { continue };
            if kind.is_dir() && name == ".git" {
                repositories.push(folder.clone());
            } else if kind.is_dir() && depth < MAX_DEPTH && !SKIP.contains(&name.as_str()) {
                open.push((entry.path(), depth + 1));
            } else if kind.is_file() && wanted(&name) {
                found.push(entry.path());
            }
        }
    }
    for list in [&mut found, &mut repositories] {
        list.sort();
        list.dedup();
    }
    Walked { files: found, repositories }
}

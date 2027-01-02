//! The extensions and plugins that are installed in editors and IDEs, which the service compares with what is known.
//!
//! Each family of editors has a module of its own. It finds the folders, and reads what is in them. Nothing is run,
//! changed or followed through a link, and what is not read is told, with why.

mod jetbrains;
mod vscode;

use serde::Serialize;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// More extensions than an editor has. What is beyond is not read.
const MOST: usize = 2000;
/// The longest name of an extension.
const LONGEST: usize = 200;

/// Where to look.
#[derive(Debug, Clone)]
pub struct Places {
    pub home: PathBuf,
    /// The folders with apps.
    pub applications: Vec<PathBuf>,
}

impl Places {
    pub fn of(home: &Path) -> Self {
        Self { home: home.to_owned(), applications: vec!["/Applications".into(), home.join("Applications")] }
    }
}

/// One editor with a folder of extensions.
#[derive(Debug, PartialEq, Serialize)]
pub struct Editor {
    /// As a person knows it. Two copies of an editor can share it.
    pub name: String,
    pub folder: PathBuf,
    /// All ecosystems that its extensions can be of.
    pub ecosystems: Vec<&'static str>,
    pub extensions: Vec<Extension>,
    pub skipped: Vec<Skipped>,
    /// False if the folder itself was not read, so nothing is known about what is in it.
    pub read: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Extension {
    pub id: String,
    pub version: String,
    /// Where it may come from. More than one if that cannot be told.
    pub ecosystems: Vec<&'static str>,
    pub origin: Origin,
    /// Unix seconds.
    pub installed: Option<i64>,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// The gallery of the editor.
    Gallery,
    /// A file or folder that someone put there.
    File,
    /// The editor keeps no note of it.
    Unknown,
}

/// Something that was not read.
#[derive(Debug, PartialEq, Serialize)]
pub struct Skipped {
    pub path: PathBuf,
    pub why: &'static str,
}

const LINK: &str = "a link, which is not followed";

/// What a family of editors says about one of its folders.
trait Folder {
    /// What changes when something is installed or removed.
    fn watched(&self) -> Vec<PathBuf>;
    fn read(&self, stop: &AtomicBool) -> Editor;
}

fn folders(places: &Places) -> Vec<Box<dyn Folder>> {
    let mut all = vscode::folders(places);
    all.extend(jetbrains::folders(places));
    all
}

/// All editors that have a folder of extensions. A stopped look is not complete.
pub fn look(places: &Places, stop: &AtomicBool) -> Vec<Editor> {
    let mut all = Vec::new();
    for folder in folders(places) {
        if stop.load(Relaxed) {
            break;
        }
        let mut editor = folder.read(stop);
        editor.extensions.sort_by(|a, b| (&a.id, &a.version, &a.path).cmp(&(&b.id, &b.version, &b.path)));
        editor.skipped.sort_by(|a, b| a.path.cmp(&b.path));
        all.push(editor);
    }
    all
}

/// Changes when something was installed or removed since, without reading the extensions.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stamp(Vec<(PathBuf, i64, i64)>);

pub fn stamp(places: &Places) -> Stamp {
    let watched = folders(places).iter().flat_map(|f| f.watched()).collect::<Vec<_>>();
    let changed = |path: PathBuf| {
        let m = fs::symlink_metadata(&path).ok()?;
        Some((path, m.mtime(), m.mtime_nsec()))
    };
    Stamp(watched.into_iter().filter_map(changed).collect())
}

/// Reads bytes as each of the files that extensions and editors write. Only for the fuzzer.
#[doc(hidden)]
pub fn fuzz(body: &[u8]) {
    vscode::fuzz(body);
    jetbrains::fuzz(body);
}

/// Whether a text that an extension says about itself can be a name.
fn named(id: &str) -> bool {
    !id.is_empty() && id.len() <= LONGEST && !id.chars().any(char::is_control)
}

/// When a file or folder last changed.
fn changed(path: &Path) -> Option<i64> {
    fs::symlink_metadata(path).ok().map(|m| m.mtime())
}

/// The folder itself, if it is one that may be read: `Err` says why not, `Ok(false)` that there is none.
fn readable(folder: &Path) -> Result<bool, &'static str> {
    match fs::symlink_metadata(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("macOS does not let it be read"),
        Ok(m) if m.is_symlink() => Err(LINK),
        Ok(m) if !m.is_dir() => Err("not a folder"),
        Ok(_) if fs::read_dir(folder).is_err() => Err("macOS does not let it be read"),
        Ok(_) => Ok(true),
    }
}

#[cfg(test)]
mod tests;

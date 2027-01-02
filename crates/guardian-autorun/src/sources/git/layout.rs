//! Where Git keeps what belongs to a folder: a folder `.git`, a file `.git` that names another one, as a worktree has, or
//! the folder itself, if it is a repository without files.

use crate::{files, walk::Folder};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Repository {
    /// Where the files are, or the repository itself without files.
    pub work: PathBuf,
    /// What is only of this worktree.
    pub gitdir: PathBuf,
    /// What all worktrees share: the settings and the hooks.
    pub common: PathBuf,
    /// A repository without files inside another repository, which Git takes for the repository while one is in it.
    pub embedded: bool,
    /// The settings of the person, which are in no repository.
    pub global: bool,
}

impl Repository {
    /// The folder of the main repository, which worktrees count as.
    pub fn main(&self) -> &Path {
        match self.common.parent() {
            Some(parent) if self.common.file_name().is_some_and(|n| n.eq_ignore_ascii_case(".git")) => parent,
            // A worktree of a repository without files.
            _ if self.gitdir != self.common => &self.common,
            _ => &self.work,
        }
    }

    /// How far links of its settings may lead.
    pub fn within(&self) -> &Path {
        // The person's own files may include files from anywhere.
        if self.global {
            return Path::new("/");
        }
        let dot_git = self.common.file_name().is_some_and(|n| n.eq_ignore_ascii_case(".git"));
        if dot_git { self.main() } else { &self.common }
    }
}

/// The text of a short file that names a folder.
fn named(file: &Path, within: &Path) -> Option<String> {
    let loaded = files::load(file, 4096, within).ok()??;
    Some(String::from_utf8_lossy(&loaded.bytes).trim_end_matches(['\n', '\r']).to_owned())
}

/// The repository of a folder that holds `.git`.
pub fn dot_git(folder: &Path) -> Option<Repository> {
    let dot = folder.join(".git");
    let gitdir =
        if fs::metadata(&dot).ok()?.is_dir() { dot } else { folder.join(named(&dot, folder)?.strip_prefix("gitdir:")?.trim_start()) };
    let gitdir = fs::canonicalize(gitdir).ok()?;
    let common = named(&gitdir.join("commondir"), &gitdir).and_then(|to| fs::canonicalize(gitdir.join(to)).ok());
    Some(Repository { work: folder.to_owned(), common: common.unwrap_or_else(|| gitdir.clone()), gitdir, embedded: false, global: false })
}

/// The repository that a folder is the root of, if it is one.
pub fn at(folder: &Folder) -> Option<Repository> {
    if folder.has(".git") {
        return dot_git(&folder.path);
    }
    if !is_bare(folder) {
        return None;
    }
    // Some keep the repository in a folder such as `.bare`, which a file `.git` next to it names. That one is read as the
    // repository of the folder above.
    let around = folder.repository.as_deref().and_then(dot_git);
    let own = around.as_ref().is_some_and(|r| r.common == folder.path);
    (!own).then(|| Repository {
        work: folder.path.clone(),
        gitdir: folder.path.clone(),
        common: folder.path.clone(),
        embedded: folder.repository.is_some(),
        global: false,
    })
}

/// What makes Git take a folder for a repository.
pub fn is_bare(folder: &Folder) -> bool {
    let has = |wanted: &str, dir: bool| folder.entries.iter().any(|(n, kind)| n.eq_ignore_ascii_case(wanted) && kind.is_dir() == dir);
    has("HEAD", false) && has("objects", true) && has("refs", true)
}

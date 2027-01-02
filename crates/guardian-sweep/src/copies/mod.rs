//! Where the copies of an ecosystem can lie. One module each, and this list is the only place that names them.
//!
//! To add one: write its module, then add it to [`ALL`].

mod npm;
mod pypi;

use crate::{
    Places,
    walk::{Job, Take},
};
use std::path::{Path, PathBuf};

pub(crate) trait Copies: Sync {
    /// As [`guardian_registry::Ecosystem::id`].
    fn ecosystem(&self) -> &'static str;
    /// Where to begin besides the project folders: global installs and download caches.
    fn roots(&self, places: &Places) -> Vec<Job>;
    /// Whether a folder that the walk came by is one of its own: the sort of folder, and whether it is a cache.
    fn claims(&self, folder: &Path, name: &str) -> Option<(u8, bool)>;
    /// Reads one such folder.
    fn read(&self, sort: u8, take: &mut Take);
    /// Files of a copy that stay behind when its folder is removed, such as ones that run with every start of Python.
    fn files(&self, _copy: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Caches below home that hold copies under names that say nothing.
    fn unsearched(&self) -> &'static [&'static str];
    /// Every reader of what others wrote, for the fuzzer.
    fn read_any(&self, body: &[u8]);
}

pub(crate) static ALL: &[&dyn Copies] = &[&npm::Npm, &pypi::PyPi];

/// What the module of an ecosystem is to the registry, for its spelling of names.
pub(crate) fn spelled(ecosystem: &str, package: &str) -> String {
    guardian_registry::by_id(ecosystem).map_or_else(|| package.to_owned(), |e| e.normalize(package))
}

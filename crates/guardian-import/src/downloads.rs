//! The downloads that tools keep of what did not pass through us, each with its checksum, for the service to compare.
//! Only names and checksums leave this module.

use crate::caches_in;
use guardian_registry::{Ecosystem, Outside, Pin};
use serde::Serialize;
use std::{
    collections::HashMap,
    ffi::{c_uchar, c_void},
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// More downloads than a Mac keeps.
const MOST: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Download {
    pub package: String,
    pub version: String,
    pub sha256: String,
    /// When the file was last changed. Unix seconds.
    pub at: i64,
}

/// The checksums of files already read, so each is read only once. Kept in memory: a note on disk could be changed.
#[derive(Default)]
pub struct Read256(HashMap<PathBuf, (Version, String)>);

/// Its size and when it last changed, which nobody can set back.
type Version = (u64, i64, i64);

/// For each ecosystem with downloads of its own, all that are there now.
pub fn downloads(home: &Path, stop: &AtomicBool, read: &mut Read256) -> Vec<(&'static str, Vec<Download>)> {
    let with = guardian_registry::ALL.iter().filter_map(|&e| e.outside().map(|o| (e, o)));
    with.map(|(ecosystem, outside)| (ecosystem.id(), of(ecosystem, outside, home, stop, read))).collect()
}

fn of(ecosystem: &'static dyn Ecosystem, outside: &Outside, home: &Path, stop: &AtomicBool, read: &mut Read256) -> Vec<Download> {
    let folder = home.join(outside.downloads);
    let Ok(files) = fs::canonicalize(home.join(outside.files)) else { return Vec::new() };
    let mut names: Vec<_> =
        fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    if names.is_empty() {
        return Vec::new();
    }
    names.sort();
    names.truncate(MOST);
    // What is installed tells names apart that a download leaves out.
    let installed: Vec<Pin> = caches_in(&[ecosystem], home, stop)
        .into_iter()
        .filter(|i| !i.project.is_empty())
        .map(|i| Pin { package: i.package, version: i.version })
        .collect();
    names
        .iter()
        .filter_map(|name| {
            let pin = ecosystem.downloaded(name, &installed)?;
            // A link may only lead to where the tool keeps its files, so nothing else is ever read.
            let file = fs::canonicalize(folder.join(name)).ok().filter(|f| f.starts_with(&files))?;
            let meta = fs::symlink_metadata(&file).ok().filter(|m| m.is_file())?;
            let version = (meta.len(), meta.ctime(), meta.ctime_nsec());
            let sha256 = match read.0.get(&file) {
                Some((known, sha256)) if *known == version => sha256.clone(),
                _ => {
                    let sha256 = checksum(&file, stop).ok()?;
                    read.0.insert(file, (version, sha256.clone()));
                    sha256
                }
            };
            Some(Download { package: pin.package, version: pin.version, sha256, at: meta.mtime() })
        })
        .collect()
}

/// SHA-256 with the library of macOS, which uses the instructions of the processor for it.
#[repr(C)]
struct State([u32; 26]);

unsafe extern "C" {
    fn CC_SHA256_Init(state: *mut State) -> i32;
    fn CC_SHA256_Update(state: *mut State, data: *const c_void, length: u32) -> i32;
    fn CC_SHA256_Final(digest: *mut c_uchar, state: *mut State) -> i32;
}

/// The SHA-256 of a file, in hex.
pub fn checksum(file: &Path, stop: &AtomicBool) -> io::Result<String> {
    let mut file = File::open(file)?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut state = State([0; 26]);
    // SAFETY: the state has the size of `CC_SHA256_CTX`, 104 bytes.
    unsafe { CC_SHA256_Init(&mut state) };
    loop {
        if stop.load(Relaxed) {
            return Err(io::Error::other("stopped"));
        }
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        // SAFETY: the first `n` bytes of the buffer were just read, and `n` fits.
        unsafe { CC_SHA256_Update(&mut state, buffer.as_ptr().cast(), n as u32) };
    }
    let mut digest = [0u8; 32];
    // SAFETY: a SHA-256 digest has 32 bytes.
    unsafe { CC_SHA256_Final(digest.as_mut_ptr(), &mut state) };
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn reads_only_what_the_tool_keeps() {
        let home = tempfile::tempdir().unwrap();
        let write = |path: &str, body: &str| {
            fs::create_dir_all(home.path().join(path).parent().unwrap()).unwrap();
            fs::write(home.path().join(path), body).unwrap();
        };
        let link = |name: &str, to: &str| symlink(to, home.path().join("Library/Caches/Homebrew/Cask").join(name)).unwrap();
        write("Library/Caches/Homebrew/downloads/1--App.dmg", "abc");
        write("Library/Caches/Homebrew/downloads/2--live.zip", "");
        write("secret", "not a download");
        fs::create_dir_all(home.path().join("Library/Caches/Homebrew/Cask")).unwrap();
        link("app--1.2.dmg", "../downloads/1--App.dmg");
        link("live--3.zip", "../downloads/2--live.zip");
        link("gone--1.dmg", "../downloads/none");
        link("sly--1.dmg", "../../../../secret");
        link("sly--2.dmg", "../downloads/../../../../secret");
        let mut read = Read256::default();
        let found = downloads(home.path(), &AtomicBool::new(false), &mut read);
        let [(eco, files)] = &found[..] else { panic!("{found:?}") };
        let seen: Vec<_> = files.iter().map(|f| (f.package.as_str(), f.version.as_str(), &f.sha256[..8])).collect();
        assert_eq!((*eco, seen), ("homebrew", vec![("cask/app", "1.2", "ba7816bf"), ("cask/live", "3", "e3b0c442")]));
        assert_eq!(read.0.len(), 2);
    }
}

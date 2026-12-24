//! Collects what is on this Mac already: the versions that lockfiles pin and those that tools keep in their caches.
//!
//! It runs as the person who is logged in, never as root. It only reads, and it does not follow links.

use guardian_registry::{Cache, Ecosystem, Pin, Read as Wanted, is_manifest};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File, FileType},
    io::Read,
    os::unix::fs::MetadataExt,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// Compared without case, as macOS does.
const USUAL: &[&str] = &[
    "Development",
    "Developer",
    "Projects",
    "Code",
    "src",
    "dev",
    "git",
    "repos",
    "workspace",
    "Work",
    "IdeaProjects",
    "StudioProjects",
    "AndroidStudioProjects",
    "PycharmProjects",
    "WebstormProjects",
    "RustroverProjects",
];
/// Folders of dependencies and build results. Hidden folders are skipped as well.
const SKIPPED: &[&str] = &["node_modules", "target", "build", "dist", "out", "venv", "__pycache__", "Pods", "DerivedData", "vendor"];
const DEPTH: usize = 12;
const WORKERS: usize = 4;
const MAX_LOCKFILE: u64 = 64 << 20;
const MAX_CACHE_ENTRY: u64 = 4 << 20;
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub ecosystem: &'static str,
    /// Empty for what a cache holds.
    pub project: String,
    pub package: String,
    pub version: String,
    /// When the file was last changed. Unix seconds.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub folders: usize,
    pub lockfiles: usize,
    pub packages: usize,
}

/// Folders below home where people usually keep code, as far as they exist.
pub fn usual_folders(home: &Path) -> Vec<PathBuf> {
    // Taken from what is there: asking for "Code" and "code" would find one folder twice on most Macs.
    let mut found: Vec<(usize, PathBuf)> = entries(home)
        .into_iter()
        .filter(|(_, kind)| kind.is_dir())
        .filter_map(|(name, _)| Some((USUAL.iter().position(|u| name.eq_ignore_ascii_case(u))?, home.join(name))))
        .collect();
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// Lockfiles below the given folders. `progress` is called from several threads, but never twice at once.
pub fn projects(folders: &[PathBuf], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Vec<Item> {
    projects_in(guardian_registry::ALL, folders, stop, progress)
}

/// The caches of all ecosystems below home.
pub fn caches(home: &Path, stop: &AtomicBool) -> Vec<Item> {
    caches_in(guardian_registry::ALL, home, stop)
}

struct Folder {
    path: PathBuf,
    depth: usize,
    /// The nearest Git root so far, and the outermost folder with a manifest.
    git: Option<Arc<str>>,
    manifest: Option<Arc<str>>,
}

fn projects_in(ecosystems: &[&dyn Ecosystem], folders: &[PathBuf], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Vec<Item> {
    let found = Mutex::new(Found::new());
    let (walked, lockfiles) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let told = Mutex::new(None::<Instant>);
    let tell = || {
        let packages = found.lock().unwrap().len();
        progress(Progress { folders: walked.load(Relaxed), lockfiles: lockfiles.load(Relaxed), packages });
    };
    let roots = apart(folders).into_iter().map(|f| Folder { path: f.clone(), depth: 0, git: None, manifest: None }).collect();
    crawl(roots, stop, |mut folder: Folder| {
        let entries = entries(&folder.path);
        // The same rules as for running tools. A home folder can be a Git repository, but it is not a project.
        if folder.path.parent() != Some(Path::new("/Users")) {
            if entries.iter().any(|(name, _)| name == ".git") {
                folder.git = Some(text(&folder.path));
            }
            // A stray manifest in the scanned folder would make one project of everything in it.
            if folder.depth > 0 && folder.manifest.is_none() && entries.iter().any(|(name, _)| name.to_str().is_some_and(is_manifest)) {
                folder.manifest = Some(text(&folder.path));
            }
        }
        let (mut project, mut more) = (None, Vec::new());
        for (name, kind) in entries {
            if stop.load(Relaxed) {
                break;
            }
            if kind.is_dir() {
                if folder.depth < DEPTH && !skipped(&name) {
                    let (path, depth) = (folder.path.join(name), folder.depth + 1);
                    more.push(Folder { path, depth, git: folder.git.clone(), manifest: folder.manifest.clone() });
                }
                continue;
            }
            let Some(name) = name.to_str().filter(|_| kind.is_file()) else { continue };
            let mut owners = ecosystems.iter().filter(|e| e.lockfiles().contains(&name)).peekable();
            if owners.peek().is_none() {
                continue;
            }
            let Some((body, at)) = read(&folder.path.join(name), MAX_LOCKFILE) else { continue };
            lockfiles.fetch_add(1, Relaxed);
            let project =
                project.get_or_insert_with(|| folder.git.clone().or_else(|| folder.manifest.clone()).unwrap_or_else(|| text(&folder.path)));
            for ecosystem in owners {
                let pins = ecosystem.locked(name, &body);
                let mut found = found.lock().unwrap();
                pins.into_iter().for_each(|pin| add(&mut found, ecosystem.id(), project, pin, at));
            }
        }
        walked.fetch_add(1, Relaxed);
        if let Ok(mut told) = told.try_lock()
            && told.is_none_or(|t| t.elapsed() >= PAUSE)
        {
            tell();
            *told = Some(Instant::now());
        }
        more
    });
    tell();
    items(found)
}

struct Shelf {
    ecosystem: &'static dyn Ecosystem,
    cache: &'static Cache,
    path: PathBuf,
    /// The path below the folder of the cache.
    below: String,
    depth: usize,
}

fn caches_in(ecosystems: &[&'static dyn Ecosystem], home: &Path, stop: &AtomicBool) -> Vec<Item> {
    let found = Mutex::new(Found::new());
    let nowhere: Arc<str> = Arc::from("");
    let roots = ecosystems
        .iter()
        .flat_map(|&ecosystem| ecosystem.caches().iter().map(move |cache| (ecosystem, cache)))
        .map(|(ecosystem, cache)| Shelf { ecosystem, cache, path: home.join(cache.folder), below: String::new(), depth: 0 })
        .filter(|s| fs::symlink_metadata(&s.path).is_ok_and(|m| m.is_dir()))
        .collect();
    crawl(roots, stop, |shelf: Shelf| {
        let Shelf { ecosystem, cache, .. } = shelf;
        let (mut pins, mut more) = (Vec::new(), Vec::new());
        for (name, kind) in entries(&shelf.path) {
            if stop.load(Relaxed) {
                break;
            }
            let Some(name) = name.to_str() else { continue };
            let below = if shelf.below.is_empty() { name.to_owned() } else { format!("{}/{name}", shelf.below) };
            if kind.is_dir() {
                if shelf.depth < cache.depth {
                    more.push(Shelf { ecosystem, cache, path: shelf.path.join(name), below, depth: shelf.depth + 1 });
                }
            } else if kind.is_file() {
                let wanted = match cache.read {
                    Wanted::Nothing => false,
                    Wanted::Named(only) => name == only,
                    Wanted::All => true,
                };
                let pin = if wanted {
                    read(&shelf.path.join(name), MAX_CACHE_ENTRY).and_then(|(body, at)| Some((ecosystem.cached(cache, &below, &body)?, at)))
                } else {
                    // Most files are of no interest, so their time is asked for only afterwards.
                    ecosystem
                        .cached(cache, &below, &[])
                        .and_then(|pin| Some((pin, fs::symlink_metadata(shelf.path.join(name)).ok()?.mtime())))
                };
                pins.extend(pin);
            }
        }
        let mut found = found.lock().unwrap();
        pins.into_iter().for_each(|(pin, at)| add(&mut found, ecosystem.id(), &nowhere, pin, at));
        more
    });
    items(found)
}

/// Every pin once per ecosystem and project, with the time of its newest file.
type Found = BTreeMap<(&'static str, Arc<str>, Pin), i64>;

fn add(found: &mut Found, ecosystem: &'static str, project: &Arc<str>, pin: Pin, at: i64) {
    let newest = found.entry((ecosystem, project.clone(), pin)).or_insert(at);
    *newest = at.max(*newest);
}

fn items(found: Mutex<Found>) -> Vec<Item> {
    let found = found.into_inner().unwrap();
    let item = |((ecosystem, project, pin), at): ((&'static str, Arc<str>, Pin), i64)| Item {
        ecosystem,
        project: project.to_string(),
        package: pin.package,
        version: pin.version,
        at,
    };
    found.into_iter().map(item).collect()
}

/// Works through jobs that can lead to more jobs, on a few threads.
fn crawl<J: Send>(jobs: Vec<J>, stop: &AtomicBool, work: impl Fn(J) -> Vec<J> + Sync) {
    // The jobs that wait, and how many are being worked on.
    let (state, changed) = (Mutex::new((jobs, 0usize)), Condvar::new());
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(WORKERS);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut now = state.lock().unwrap();
                while !stop.load(Relaxed) {
                    if let Some(job) = now.0.pop() {
                        now.1 += 1;
                        drop(now);
                        // A parser that trips over a strange file must not leave the other threads waiting.
                        let more = catch_unwind(AssertUnwindSafe(|| work(job))).unwrap_or_default();
                        now = state.lock().unwrap();
                        now.0.extend(more);
                        now.1 -= 1;
                        changed.notify_all();
                    } else if now.1 > 0 {
                        now = changed.wait(now).unwrap();
                    } else {
                        break;
                    }
                }
            });
        }
    });
}

/// The given folders that are real folders, without those that the walk of another one covers anyway.
fn apart(folders: &[PathBuf]) -> Vec<&PathBuf> {
    let mut seen = HashSet::new();
    let real: Vec<_> =
        folders.iter().filter(|f| fs::symlink_metadata(f).is_ok_and(|m| m.is_dir() && seen.insert((m.dev(), m.ino())))).collect();
    let covers = |outer: &Path, inner: &Path| {
        inner.strip_prefix(outer).is_ok_and(|rest| (1..=DEPTH).contains(&rest.iter().count()) && !rest.iter().any(skipped))
    };
    real.iter().copied().filter(|inner| !real.iter().any(|outer| covers(outer, inner))).collect()
}

fn skipped(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else { return false };
    // Git worktrees of Claude live in `.claude`.
    (name.starts_with('.') && name != ".claude") || SKIPPED.contains(&name) || name.ends_with(".app")
}

/// What a folder holds. Links show as links. Nothing for a folder that cannot be read.
fn entries(folder: &Path) -> Vec<(OsString, FileType)> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| Some((e.file_name(), e.file_type().ok()?))).collect()
}

/// The content and time of a file, unless it is a link or larger than `max`.
fn read(path: &Path, max: u64) -> Option<(Vec<u8>, i64)> {
    let meta = fs::symlink_metadata(path).ok().filter(|m| m.is_file() && m.len() <= max)?;
    let mut body = Vec::with_capacity(meta.len() as usize);
    // It can grow while it is read.
    File::open(path).ok()?.take(max + 1).read_to_end(&mut body).ok()?;
    (body.len() as u64 <= max).then_some((body, meta.mtime()))
}

fn text(path: &Path) -> Arc<str> {
    path.to_string_lossy().into()
}

#[cfg(test)]
mod tests;

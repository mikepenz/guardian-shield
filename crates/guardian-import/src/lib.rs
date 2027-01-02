//! Collects what is on this Mac already: the versions that lockfiles pin and those that tools keep in their caches, the
//! repositories other than the public ones that projects and settings name, and the [`editors`] with their extensions.
//!
//! It runs as the person who is logged in, never as root. It only reads, and it does not follow links.

mod downloads;
pub mod editors;

pub use downloads::{Download, Read256, downloads};

use guardian_registry::{Address, Cache, Ecosystem, Pin, Read as Wanted, Stamp, is_manifest};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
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
const MAX_SETTINGS: u64 = 1 << 20;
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

/// A repository that is not one of the public ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub ecosystem: &'static str,
    pub address: Address,
    /// The project folders that name it. For the settings of the person, the path of the file.
    pub places: Vec<String>,
}

/// What a version stood for according to a lockfile of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stamped {
    pub ecosystem: &'static str,
    pub project: String,
    pub package: String,
    pub version: String,
    pub stands_for: String,
    /// When the oldest lockfile that says so was last changed. Unix seconds.
    pub at: i64,
}

/// What the look through project folders found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub items: Vec<Item>,
    pub stamps: Vec<Stamped>,
    pub repositories: Vec<Repository>,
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

/// Lockfiles and settings below the given folders. `progress` is called from several threads, but never twice at once.
pub fn projects(folders: &[PathBuf], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Found {
    projects_in(guardian_registry::ALL, folders, stop, progress)
}

/// The repositories that the settings of the person below home name.
pub fn settings(home: &Path) -> Vec<Repository> {
    settings_in(guardian_registry::ALL, home)
}

/// Both lists as one, with each repository once.
pub fn merge(first: Vec<Repository>, second: Vec<Repository>) -> Vec<Repository> {
    let mut all = Places::new();
    for r in first.into_iter().chain(second) {
        all.entry((r.ecosystem, r.address)).or_default().extend(r.places);
    }
    repositories(all)
}

/// The caches of all ecosystems below home, and what is installed for the whole Mac.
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

fn projects_in(ecosystems: &[&dyn Ecosystem], folders: &[PathBuf], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Found {
    let (found, places) = (Mutex::new(Pins::new()), Mutex::new(Places::new()));
    let stamps = Mutex::new(Stamps::new());
    let (walked, lockfiles) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let told = Mutex::new(None::<Instant>);
    let tell = || {
        let packages = found.lock().unwrap().len();
        progress(Progress { folders: walked.load(Relaxed), lockfiles: lockfiles.load(Relaxed), packages });
    };
    let roots = apart(folders).into_iter().map(|f| Folder { path: f.clone(), depth: 0, git: None, manifest: None }).collect();
    crawl(roots, stop, |mut folder: Folder| {
        let entries = entries(&folder.path);
        let has_manifest = || entries.iter().any(|(name, _)| name.to_str().is_some_and(is_manifest));
        // The same rules as for running tools. A home folder can be a Git repository, but it is not a project.
        if folder.path.parent() != Some(Path::new("/Users")) {
            if entries.iter().any(|(name, _)| name == ".git") {
                folder.git = Some(text(&folder.path));
            }
            // A stray manifest in the scanned folder would make one project of everything in it.
            if folder.depth > 0 && folder.manifest.is_none() && has_manifest() {
                folder.manifest = Some(text(&folder.path));
            }
        }
        let (mut project, mut more) = (None, Vec::new());
        let named = |ecosystem: &dyn Ecosystem, file: &str, body: &[u8], project: &mut Option<Arc<str>>| {
            let repositories = custom(ecosystem, file, body);
            if !repositories.is_empty() {
                let project = project.get_or_insert_with(|| folder.project(ecosystem));
                let mut places = places.lock().unwrap();
                for address in repositories {
                    places.entry((ecosystem.id(), address)).or_default().insert(project.to_string());
                }
            }
        };
        for (name, kind) in &entries {
            if stop.load(Relaxed) {
                break;
            }
            if kind.is_dir() {
                if folder.depth < DEPTH && !skipped(name) {
                    let (path, depth) = (folder.path.join(name), folder.depth + 1);
                    more.push(Folder { path, depth, git: folder.git.clone(), manifest: folder.manifest.clone() });
                }
                continue;
            }
            let Some(name) = name.to_str().filter(|_| kind.is_file()) else { continue };
            let locks = ecosystems.iter().any(|e| e.lockfiles().contains(&name));
            if !locks && !ecosystems.iter().any(|e| e.is_settings(name)) {
                continue;
            }
            let Some((body, at)) = read(&folder.path.join(name), if locks { MAX_LOCKFILE } else { MAX_SETTINGS }) else { continue };
            lockfiles.fetch_add(usize::from(locks), Relaxed);
            for &ecosystem in ecosystems {
                let pinning = ecosystem.lockfiles().contains(&name);
                if pinning {
                    let project = project.get_or_insert_with(|| folder.project(ecosystem));
                    for stamp in ecosystem.stamps(name, &body) {
                        let mut stamps = stamps.lock().unwrap();
                        let oldest = stamps.entry((ecosystem.id(), project.clone(), stamp)).or_insert(at);
                        *oldest = at.min(*oldest);
                    }
                    let pins = ecosystem.locked(name, &body);
                    let mut found = found.lock().unwrap();
                    pins.into_iter().for_each(|pin| add(&mut found, ecosystem.id(), project, pin, at));
                }
                if pinning || ecosystem.is_settings(name) {
                    named(ecosystem, name, &body, &mut project);
                }
            }
        }
        if has_manifest() {
            for &ecosystem in ecosystems {
                for file in ecosystem.hidden_settings() {
                    // Most folders have none of these, which the list of entries tells without asking again.
                    let start = file.split('/').next().unwrap_or_default();
                    if !entries.iter().any(|(name, _)| name == start) {
                        continue;
                    }
                    if let Some((body, _)) = plain(&folder.path, file).and_then(|path| read(&path, MAX_SETTINGS)) {
                        named(ecosystem, file_name(file), &body, &mut project);
                    }
                }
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
    let stamped = |((ecosystem, project, s), at): ((&'static str, Arc<str>, Stamp), i64)| Stamped {
        ecosystem,
        project: project.to_string(),
        package: s.package,
        version: s.version,
        stands_for: s.stands_for,
        at,
    };
    let stamps = stamps.into_inner().unwrap().into_iter().map(stamped).collect();
    Found { items: items(found), stamps, repositories: repositories(places.into_inner().unwrap()) }
}

impl Folder {
    fn project(&self, ecosystem: &dyn Ecosystem) -> Arc<str> {
        self.git.clone().or_else(|| self.manifest.clone()).unwrap_or_else(|| text(ecosystem.project_folder(&self.path)))
    }
}

fn settings_in(ecosystems: &[&dyn Ecosystem], home: &Path) -> Vec<Repository> {
    let mut places = Places::new();
    for &ecosystem in ecosystems {
        for below in ecosystem.home_settings() {
            let path = home.join(below);
            let files = if fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
                let wanted = |name: &OsString| name.to_str().is_some_and(|n| ecosystem.is_settings(n));
                entries(&path).into_iter().filter(|(name, _)| wanted(name)).map(|(name, _)| path.join(name)).collect()
            } else {
                vec![path]
            };
            for file in files {
                // Many people keep their settings in one folder and link to them.
                let Some((body, _)) = fs::canonicalize(&file).ok().and_then(|f| read(&f, MAX_SETTINGS)) else { continue };
                let name = file.file_name().and_then(OsStr::to_str).unwrap_or_default();
                // A parser that trips over a strange file must not take the others with it.
                let found = catch_unwind(AssertUnwindSafe(|| custom(ecosystem, name, &body))).unwrap_or_default();
                for address in found {
                    places.entry((ecosystem.id(), address)).or_default().insert(file.to_string_lossy().into_owned());
                }
            }
        }
    }
    repositories(places)
}

/// The repositories of a file, without the public ones and those on this Mac. A public host without encryption stays
/// in, since that is not safe.
fn custom(ecosystem: &dyn Ecosystem, file: &str, body: &[u8]) -> Vec<Address> {
    let public = |a: &Address| {
        let known = || guardian_registry::for_host(&a.host).is_some() || ecosystem.forwarders().contains(&a.host.as_str());
        a.secure && a.port == 443 && known()
    };
    ecosystem.repositories(file, body).into_iter().filter(|a| !a.is_local() && !public(a)).collect()
}

/// A path below a folder that goes through no link on the way there. The end of it is for [`read`] to check.
fn plain(folder: &Path, below: &str) -> Option<PathBuf> {
    let mut path = folder.to_owned();
    let mut parts = below.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let on_the_way = parts.peek().is_some();
        let kind = fs::symlink_metadata(&path).ok()?.file_type();
        if kind.is_symlink() || (on_the_way && !kind.is_dir()) {
            return None;
        }
    }
    Some(path)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Every repository once per ecosystem, with the places that name it.
type Places = BTreeMap<(&'static str, Address), BTreeSet<String>>;

fn repositories(places: Places) -> Vec<Repository> {
    let repository = |((ecosystem, address), places): ((&'static str, Address), BTreeSet<String>)| Repository {
        ecosystem,
        address,
        places: places.into_iter().collect(),
    };
    places.into_iter().map(repository).collect()
}

struct Shelf {
    ecosystem: &'static dyn Ecosystem,
    cache: &'static Cache,
    path: PathBuf,
    /// The place it is installed in, or empty for a cache.
    project: Arc<str>,
    /// The path below the folder of the cache.
    below: String,
    depth: usize,
}

fn caches_in(ecosystems: &[&'static dyn Ecosystem], home: &Path, stop: &AtomicBool) -> Vec<Item> {
    let found = Mutex::new(Pins::new());
    let nowhere: Arc<str> = Arc::from("");
    let roots = ecosystems
        .iter()
        .flat_map(|&ecosystem| ecosystem.caches().iter().map(move |cache| (ecosystem, cache)))
        .map(|(ecosystem, cache)| (ecosystem, cache, nowhere.clone()))
        .chain(
            ecosystems
                .iter()
                .flat_map(|&ecosystem| ecosystem.installed().iter().map(move |i| (ecosystem, &i.packages, Arc::from(i.place)))),
        )
        // A whole path replaces the one of the home folder.
        .map(|(ecosystem, cache, project)| Shelf {
            ecosystem,
            cache,
            project,
            path: home.join(cache.folder),
            below: String::new(),
            depth: 0,
        })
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
                    more.push(Shelf {
                        ecosystem,
                        cache,
                        project: shelf.project.clone(),
                        path: shelf.path.join(name),
                        below,
                        depth: shelf.depth + 1,
                    });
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
        pins.into_iter().for_each(|(pin, at)| add(&mut found, ecosystem.id(), &shelf.project, pin, at));
        more
    });
    items(found)
}

/// Every stamp once per ecosystem and project, with the time of its oldest file.
type Stamps = BTreeMap<(&'static str, Arc<str>, Stamp), i64>;

/// Every pin once per ecosystem and project, with the time of its newest file.
type Pins = BTreeMap<(&'static str, Arc<str>, Pin), i64>;

fn add(found: &mut Pins, ecosystem: &'static str, project: &Arc<str>, pin: Pin, at: i64) {
    let newest = found.entry((ecosystem, project.clone(), pin)).or_insert(at);
    *newest = at.max(*newest);
}

fn items(found: Mutex<Pins>) -> Vec<Item> {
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

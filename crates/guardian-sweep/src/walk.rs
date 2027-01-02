//! The walk through the folders. It knows nothing of any ecosystem: a folder that one of them claims is read by it.

use crate::{
    Copy, Places,
    copies::{self, Copies},
    persistence,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, FileType},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

/// Folders of build results, of Git and of the Trash, which can hold very much and no package that could run.
const SKIPPED: &[&str] = &[".git", ".Trash", "DerivedData"];
/// Dependencies of dependencies go deep.
const DEPTH: usize = 40;

pub(crate) struct Job {
    pub path: PathBuf,
    pub depth: usize,
    pub cached: bool,
    pub how: How,
}

#[derive(Clone, Copy)]
pub(crate) enum How {
    /// An ordinary folder.
    Walk,
    /// One that an ecosystem reads, with a number of its own for the sort of folder.
    Read(&'static dyn Copies, u8),
}

impl Job {
    /// An ordinary folder to begin with.
    pub fn walk(path: PathBuf, cached: bool) -> Self {
        Self { path, depth: 0, cached, how: How::Walk }
    }
    pub fn read(path: PathBuf, cached: bool, by: &'static dyn Copies, sort: u8) -> Self {
        Self { path, depth: 0, cached, how: How::Read(by, sort) }
    }
}

#[derive(Default)]
pub(crate) struct Gathered {
    pub copies: BTreeMap<(PathBuf, String), Copy>,
    pub unreadable: BTreeSet<PathBuf>,
    pub unsearched: BTreeSet<PathBuf>,
    /// Folders with settings of agents, editors or workflows, which traces are looked for in.
    pub projects: BTreeSet<PathBuf>,
    /// Folders that Python imports from.
    pub sites: BTreeSet<PathBuf>,
}

/// What reading one folder brings.
pub(crate) struct Take<'a> {
    job: &'a Job,
    by: &'static str,
    more: Vec<Job>,
    copies: Vec<(PathBuf, Copy)>,
    unreadable: Vec<PathBuf>,
    site: bool,
}

impl Take<'_> {
    /// The folder that is being read.
    pub fn folder(&self) -> &Path {
        &self.job.path
    }

    /// What it holds. Links show as links, which nothing here follows.
    pub fn entries(&mut self) -> Vec<(OsString, FileType)> {
        match fs::read_dir(&self.job.path) {
            Ok(all) => all.flatten().filter_map(|e| Some((e.file_name(), e.file_type().ok()?))).collect(),
            Err(e) => {
                if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
                    self.unreadable.push(self.job.path.clone());
                }
                Vec::new()
            }
        }
    }

    /// Names of the folders in it, as far as they are text. A name that is not cannot be in an advisory.
    pub fn folders(&mut self) -> Vec<String> {
        self.entries().into_iter().filter(|(_, kind)| kind.is_dir()).filter_map(|(name, _)| name.into_string().ok()).collect()
    }

    pub fn files(&mut self) -> Vec<String> {
        self.entries().into_iter().filter(|(_, kind)| kind.is_file()).filter_map(|(name, _)| name.into_string().ok()).collect()
    }

    /// Reads another folder as the same ecosystem.
    pub fn open(&mut self, path: PathBuf, by: &'static dyn Copies, sort: u8) {
        if self.job.depth < DEPTH {
            self.more.push(Job { path, depth: self.job.depth + 1, cached: self.job.cached, how: How::Read(by, sort) });
        }
    }

    /// Notes that Python imports from the folder that is being read.
    pub fn site(&mut self) {
        self.site = true;
    }

    pub fn copy(&mut self, path: PathBuf, package: String, version: String) {
        let sane = |s: &str| !s.is_empty() && s.len() <= 214 && !s.chars().any(|c| c.is_control() || c.is_whitespace());
        if sane(&package) && sane(&version) {
            self.copies.push((path, Copy { ecosystem: self.by, package, version, cached: self.job.cached }));
        }
    }
}

fn run(job: &Job, marks: &BTreeSet<&str>, gathered: &Mutex<Gathered>) -> Vec<Job> {
    let by = match job.how {
        How::Read(by, _) => by.ecosystem(),
        How::Walk => "",
    };
    let mut take = Take { job, by, more: Vec::new(), copies: Vec::new(), unreadable: Vec::new(), site: false };
    let mut project = false;
    match job.how {
        How::Read(by, sort) => by.read(sort, &mut take),
        How::Walk => {
            for name in take.folders() {
                project |= marks.contains(name.as_str());
                let path = job.path.join(&name);
                let claimed = copies::ALL.iter().find_map(|&c| c.claims(&path, &name).map(|claim| (c, claim)));
                if let Some((by, (sort, cache))) = claimed {
                    take.more.push(Job { path, depth: job.depth + 1, cached: job.cached || cache, how: How::Read(by, sort) });
                } else if job.depth < DEPTH && !SKIPPED.contains(&name.as_str()) && !name.ends_with(".app") {
                    take.more.push(Job { path, depth: job.depth + 1, cached: job.cached, how: How::Walk });
                }
            }
        }
    }
    let Take { more, copies, unreadable, site, .. } = take;
    if project || site || !copies.is_empty() || !unreadable.is_empty() {
        let mut all = gathered.lock().unwrap();
        if project {
            all.projects.insert(job.path.clone());
        }
        if site {
            all.sites.insert(job.path.clone());
        }
        for (path, copy) in copies {
            // Found by the walk and as a cache, it counts as cached.
            let key = (path, format!("{} {} {}", copy.ecosystem, copy.package, copy.version));
            let there = all.copies.entry(key).or_insert_with(|| copy.clone());
            there.cached |= copy.cached;
        }
        all.unreadable.extend(unreadable);
    }
    more
}

pub(crate) fn walk(places: &Places, folders: &[PathBuf], stop: &AtomicBool) -> Gathered {
    let gathered = Mutex::new(Gathered::default());
    let mut jobs: Vec<Job> = folders.iter().map(|f| Job::walk(f.clone(), false)).collect();
    for &by in copies::ALL {
        // A link is not followed, also where one stands in the place of a folder.
        jobs.extend(by.roots(places).into_iter().filter(|j| fs::symlink_metadata(&j.path).is_ok_and(|m| m.is_dir())));
        let mut all = gathered.lock().unwrap();
        all.unsearched.extend(by.unsearched().iter().map(|f| places.home.join(f)).filter(|f| f.is_dir()));
    }
    let marks = persistence::project_marks();
    guardian_import::crawl(jobs, stop, |job| run(&job, &marks, &gathered));
    gathered.into_inner().unwrap()
}

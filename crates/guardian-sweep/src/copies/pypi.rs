//! What pip, uv, Poetry and pipx put on a Mac: `site-packages` folders anywhere, uv's caches and the wheels that pip built.
//! pip's download cache names its files by their address, hashed, so it cannot be searched by name.

use super::{Copies, spelled};
use crate::{
    Places,
    walk::{Job, Take},
};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub(super) struct PyPi;

/// A folder that Python imports from.
const SITE: u8 = 0;
/// uv's cache of wheels from PyPI: a folder per name.
const WHEELS: u8 = 1;
/// uv's unpacked wheels: each folder in it is one that Python imports from.
const UNPACKED: u8 = 2;
/// uv's cache of source distributions: a folder per name, with one per version.
const SOURCES: u8 = 3;
const VERSIONS: u8 = 4;
/// The wheels that pip built itself, somewhere below.
const BUILT: u8 = 5;

/// Where Pythons and their environments are, below home.
const HOME: &[&str] = &[
    "Library/Python",
    ".local/lib",
    ".pyenv/versions",
    ".local/pipx/venvs",
    ".local/share/pipx/venvs",
    "Library/Application Support/pipx/venvs",
    ".local/share/uv/tools",
    ".local/share/uv/python",
    ".virtualenvs",
    "Library/Caches/pypoetry/virtualenvs",
    ".local/share/mise/installs/python",
    ".asdf/installs/python",
    "miniconda3",
    "miniforge3",
    "anaconda3",
];
const SYSTEM: &[&str] = &["Library/Frameworks/Python.framework/Versions", "opt/homebrew/Caskroom/miniconda/base"];
/// Homebrew and python.org put a folder per version of Python here.
const LIBS: &[&str] = &["opt/homebrew/lib", "usr/local/lib"];
/// Programs of Homebrew that bring a Python environment of their own.
const CELLARS: &[&str] = &["opt/homebrew/Cellar", "usr/local/Cellar"];

impl Copies for PyPi {
    fn ecosystem(&self) -> &'static str {
        "pypi"
    }

    fn roots(&self, places: &Places) -> Vec<Job> {
        let home = |f: &str| places.home.join(f);
        let folders = |at: &str| fs::read_dir(places.system.join(at)).into_iter().flatten().flatten();
        let mut roots: Vec<Job> = HOME.iter().map(|f| Job::walk(home(f), false)).collect();
        roots.extend(SYSTEM.iter().map(|f| Job::walk(places.system.join(f), false)));
        for lib in LIBS {
            let pythons = folders(lib).filter(|e| e.file_name().to_string_lossy().starts_with("python"));
            roots.extend(pythons.map(|e| Job::walk(e.path(), false)));
        }
        for cellar in CELLARS {
            let versions = folders(cellar).flat_map(|program| fs::read_dir(program.path()).into_iter().flatten().flatten());
            roots.extend(versions.map(|v| Job::walk(v.path().join("libexec"), false)));
        }
        let uv = guardian_registry::by_id("pypi").into_iter().flat_map(|e| e.caches());
        roots.extend(uv.map(|c| Job::read(home(c.folder), true, &PyPi, WHEELS)));
        roots.push(Job::read(home(".cache/uv/archive-v0"), true, &PyPi, UNPACKED));
        for version in 1..=12 {
            roots.push(Job::read(home(&format!(".cache/uv/sdists-v{version}/pypi")), true, &PyPi, SOURCES));
        }
        roots.push(Job::read(home("Library/Caches/pip/wheels"), true, &PyPi, BUILT));
        roots
    }

    fn claims(&self, _folder: &Path, name: &str) -> Option<(u8, bool)> {
        matches!(name, "site-packages" | "dist-packages").then_some((SITE, false))
    }

    fn read(&self, sort: u8, take: &mut Take) {
        let folder = take.folder().to_owned();
        match sort {
            SITE => {
                take.site();
                // An old form of `egg-info` is a file.
                for (name, _) in take.entries().into_iter().filter(|(_, kind)| kind.is_dir() || kind.is_file()) {
                    if let Some((package, version)) = name.to_str().and_then(info) {
                        take.copy(folder.join(&name), package, version);
                    }
                }
            }
            WHEELS => {
                let Some(pypi) = guardian_registry::by_id("pypi") else { return };
                let Some(cache) = pypi.caches().first() else { return };
                // The folder of the cache holds one per name, each with a file per version.
                if folder.file_name().is_some_and(|n| n == "pypi") {
                    for name in take.folders() {
                        take.open(folder.join(name), &PyPi, WHEELS);
                    }
                    return;
                }
                let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
                for file in take.files() {
                    if let Some(pin) = pypi.cached(cache, &format!("{name}/{file}"), &[]) {
                        take.copy(folder.join(file), pin.package, pin.version);
                    }
                }
            }
            UNPACKED => {
                for name in take.folders() {
                    take.open(folder.join(name), &PyPi, SITE);
                }
            }
            SOURCES => {
                for name in take.folders() {
                    take.open(folder.join(name), &PyPi, VERSIONS);
                }
            }
            VERSIONS => {
                let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
                for version in take.folders().into_iter().filter(|v| is_version(v)) {
                    take.copy(folder.join(&version), spelled("pypi", &name), version);
                }
            }
            _ => {
                for (name, kind) in take.entries() {
                    if kind.is_dir() {
                        take.open(folder.join(&name), &PyPi, BUILT);
                    } else if let Some((package, version)) = name.to_str().and_then(wheel) {
                        take.copy(folder.join(&name), package, version);
                    }
                }
            }
        }
    }

    /// The `.pth` files that a package put next to itself. Python runs what is in them at every start.
    fn files(&self, copy: &Path) -> Vec<PathBuf> {
        let Some(site) = copy.parent() else { return Vec::new() };
        let Some((record, _)) = guardian_import::read(&copy.join("RECORD"), 4 << 20) else { return Vec::new() };
        let mut found: Vec<PathBuf> = started(&record).into_iter().map(|f| site.join(f)).collect();
        found.retain(|f| fs::symlink_metadata(f).is_ok());
        found
    }

    fn unsearched(&self) -> &'static [&'static str] {
        &["Library/Caches/pip/http", "Library/Caches/pip/http-v2"]
    }

    fn read_any(&self, body: &[u8]) {
        let text = String::from_utf8_lossy(body);
        info(&text);
        wheel(&text);
        started(body);
    }
}

fn is_version(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b".!+_".contains(&b))
}

fn pin(name: &str, version: &str) -> Option<(String, String)> {
    let named = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (named && is_version(version)).then(|| (spelled("pypi", name), version.to_owned()))
}

/// `name-1.0.dist-info`, or `name-1.0-py3.12.egg-info`.
fn info(folder: &str) -> Option<(String, String)> {
    if let Some(stem) = folder.strip_suffix(".dist-info") {
        let (name, version) = stem.split_once('-')?;
        return pin(name, version);
    }
    let mut parts = folder.strip_suffix(".egg-info")?.split('-');
    pin(parts.next()?, parts.next()?)
}

/// `name-1.0-py3-none-any.whl`.
fn wheel(file: &str) -> Option<(String, String)> {
    let mut parts = file.strip_suffix(".whl")?.split('-');
    pin(parts.next()?, parts.next()?)
}

/// The `.pth` files that a `RECORD` names below the folder it is in.
fn started(record: &[u8]) -> Vec<PathBuf> {
    let text = String::from_utf8_lossy(record);
    let named = text.lines().filter_map(|l| {
        let name = match l.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next()?,
            None => l.split(',').next()?,
        };
        let below = Path::new(name).components().all(|c| matches!(c, Component::Normal(_)));
        (name.ends_with(".pth") && below).then(|| PathBuf::from(name))
    });
    named.take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_what_is_installed() {
        assert_eq!(info("My_Pkg.extra-1.0.post1.dist-info"), Some(("my-pkg-extra".into(), "1.0.post1".into())));
        assert_eq!(info("old_one-2.0-py3.12.egg-info"), Some(("old-one".into(), "2.0".into())));
        assert_eq!(wheel("litellm-1.82.8-py3-none-any.whl"), Some(("litellm".into(), "1.82.8".into())));
        for other in ["pkg", "pkg.dist-info", "-1.0.dist-info", "pkg-x.dist-info", "a b-1.0.dist-info", "pkg-1.0.whl.txt"] {
            assert_eq!((info(other), wheel(other)), (None, None), "{other}");
        }
    }

    #[test]
    fn only_start_files_below_the_folder() {
        let record = b"a/__init__.py,sha256=x,1\nrun_init.pth,sha256=y,2\n../../../etc/x.pth,,\n/tmp/y.pth,,\n\"z,z.pth\",,\n";
        assert_eq!(started(record), [PathBuf::from("run_init.pth"), PathBuf::from("z,z.pth")]);
    }
}

//! What npm, pnpm, Yarn and Bun put on a Mac: `node_modules` folders anywhere, the download cache of npm, Yarn's and Bun's.
//! pnpm's store names its files by their content, so it cannot be searched by name.

use super::Copies;
use crate::{
    Places,
    walk::{Job, Take},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub(super) struct Npm;

/// A `node_modules` folder.
const MODULES: u8 = 0;
/// A folder of a scope inside one.
const SCOPE: u8 = 1;
/// pnpm's `.pnpm`, with a folder per package and version.
const STORE: u8 = 2;
/// The index of npm's download cache.
const INDEX: u8 = 3;
/// A cache of newer Yarn, with one archive per version.
const ARCHIVES: u8 = 4;
/// Bun's cache, with a folder per version, and one of its scopes.
const BUN: u8 = 5;
const BUN_SCOPE: u8 = 6;

/// Where tools install packages for everyone who uses this Mac account.
const GLOBAL: &[&str] = &[
    ".npm/_npx",
    ".npm-global",
    ".nvm/versions",
    ".fnm/node-versions",
    ".local/share/fnm/node-versions",
    "Library/Application Support/fnm/node-versions",
    ".volta/tools/image",
    ".asdf/installs/nodejs",
    ".local/share/mise/installs/node",
    ".bun/install/global",
    ".config/yarn/global",
    "Library/pnpm/global",
    ".local/share/pnpm/global",
];
/// And for the whole Mac.
const SYSTEM: &[&str] = &["opt/homebrew/lib/node_modules", "usr/local/lib/node_modules", "usr/local/n/versions"];

/// Enough for any name and version, which stand near the top of most.
const MANIFEST: u64 = 4 << 20;

#[derive(Deserialize)]
struct Manifest {
    name: Option<String>,
    version: Option<String>,
}

impl Copies for Npm {
    fn ecosystem(&self) -> &'static str {
        "npm"
    }

    fn roots(&self, places: &Places) -> Vec<Job> {
        let home = |f: &str| places.home.join(f);
        let mut roots: Vec<Job> = GLOBAL.iter().map(|f| Job::walk(home(f), false)).collect();
        for folder in SYSTEM {
            let path = places.system.join(folder);
            roots.push(match folder.ends_with("node_modules") {
                true => Job::read(path, false, &Npm, MODULES),
                false => Job::walk(path, false),
            });
        }
        let npm = guardian_registry::by_id("npm").into_iter().flat_map(|e| e.caches());
        roots.extend(npm.map(|c| Job::read(home(c.folder), true, &Npm, INDEX)));
        // Classic Yarn keeps each package in a `node_modules` folder of its own, which the walk finds.
        roots.push(Job::walk(home("Library/Caches/Yarn"), true));
        roots.push(Job::read(home(".yarn/berry/cache"), true, &Npm, ARCHIVES));
        roots.push(Job::read(home(".bun/install/cache"), true, &Npm, BUN));
        roots
    }

    fn claims(&self, folder: &Path, name: &str) -> Option<(u8, bool)> {
        match name {
            "node_modules" => Some((MODULES, false)),
            // A project can keep Yarn's cache with it.
            "cache" if folder.parent().and_then(Path::file_name).is_some_and(|p| p == ".yarn") => Some((ARCHIVES, true)),
            _ => None,
        }
    }

    fn read(&self, sort: u8, take: &mut Take) {
        let folder = take.folder().to_owned();
        match sort {
            MODULES | SCOPE => {
                for name in take.folders() {
                    let path = folder.join(&name);
                    match name.as_str() {
                        ".pnpm" if sort == MODULES => take.open(path, &Npm, STORE),
                        n if n.starts_with('.') => {}
                        n if sort == MODULES && n.starts_with('@') => take.open(path, &Npm, SCOPE),
                        _ => package(&path, take),
                    }
                }
            }
            STORE => {
                // Each holds the package and links to what it needs. `node_modules` here is links only.
                for name in take.folders().into_iter().filter(|n| n != "node_modules") {
                    let modules = folder.join(name).join("node_modules");
                    if is_folder(&modules) {
                        take.open(modules, &Npm, MODULES);
                    }
                }
            }
            INDEX => {
                for (name, kind) in take.entries() {
                    let path = folder.join(&name);
                    if kind.is_dir() {
                        take.open(path, &Npm, INDEX);
                    } else if let Some((body, _)) = guardian_import::read(&path, MANIFEST)
                        && let Some((package, version, content)) = cached(&folder, &body)
                    {
                        // The file with the download is what a tool installs from again.
                        take.copy(content.filter(|c| c.is_file()).unwrap_or(path), package, version);
                    }
                }
            }
            ARCHIVES => {
                for file in take.files() {
                    for (package, version) in archive(&file) {
                        take.copy(folder.join(&file), package, version);
                    }
                }
            }
            _ => {
                let scope = (sort == BUN_SCOPE).then(|| folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned());
                for name in take.folders() {
                    if sort == BUN && name.starts_with('@') && !name[1..].contains('@') {
                        take.open(folder.join(&name), &Npm, BUN_SCOPE);
                    } else if let Some((package, version)) = bun(&name) {
                        let package = scope.as_ref().map_or_else(|| package.to_owned(), |s| format!("{s}/{package}"));
                        take.copy(folder.join(&name), package, version.to_owned());
                    }
                }
            }
        }
    }

    fn unsearched(&self) -> &'static [&'static str] {
        &["Library/pnpm/store", ".local/share/pnpm/store", ".pnpm-store"]
    }

    fn read_any(&self, body: &[u8]) {
        let text = String::from_utf8_lossy(body);
        manifest(body);
        cached(Path::new("/cache/index-v5"), body);
        archive(&text);
        bun(&text);
    }
}

fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// One installed package, and what is installed inside it.
fn package(folder: &Path, take: &mut Take) {
    if let Some((name, version)) = guardian_import::read(&folder.join("package.json"), MANIFEST).and_then(|(body, _)| manifest(&body)) {
        take.copy(folder.to_owned(), name, version);
    }
    let inner = folder.join("node_modules");
    if is_folder(&inner) {
        take.open(inner, &Npm, MODULES);
    }
}

/// The name in the manifest counts, not the one of the folder: a package can be installed under another name.
fn manifest(body: &[u8]) -> Option<(String, String)> {
    let found: Manifest = serde_json::from_slice(body).ok()?;
    Some((found.name?, found.version?))
}

/// The version of an entry of npm's cache, and the file with its content.
fn cached(index: &Path, body: &[u8]) -> Option<(String, String, Option<PathBuf>)> {
    let npm = guardian_registry::by_id("npm")?;
    let pin = npm.cached(npm.caches().first()?, "", body)?;
    let content = || {
        let line = body.split(|b| *b == b'\n').rev().find_map(|l| {
            let json = l.splitn(2, |b| *b == b'\t').nth(1)?;
            serde_json::from_slice::<serde_json::Value>(json).ok()
        })?;
        let (algorithm, digest) = line["integrity"].as_str()?.split_whitespace().next()?.split_once('-')?;
        let hex: String = STANDARD.decode(digest).ok()?.iter().map(|b| format!("{b:02x}")).collect();
        let named = matches!(algorithm, "sha512" | "sha1" | "sha256") && hex.len() >= 8;
        named.then(|| {
            index
                .ancestors()
                .find(|a| a.ends_with("_cacache"))
                .map(|c| c.join("content-v2").join(algorithm).join(&hex[..2]).join(&hex[2..4]).join(&hex[4..]))
        })?
    };
    Some((pin.package, pin.version, content()))
}

/// `name-npm-1.2.3-<hash>-<hash>.zip`. In the name of a scoped package the slash is a dash too, so every way to split it
/// is returned: only the real one is the name of a package that an advisory knows.
fn archive(file: &str) -> Vec<(String, String)> {
    let Some((name, mut version)) = file.strip_suffix(".zip").and_then(|f| f.split_once("-npm-")) else { return Vec::new() };
    for _ in 0..2 {
        match version.rsplit_once('-') {
            Some((before, hash)) if hash.len() >= 4 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => version = before,
            _ => break,
        }
    }
    if !version.starts_with(|c: char| c.is_ascii_digit()) {
        return Vec::new();
    }
    let names: Vec<String> = match name.starts_with('@') {
        true => name.match_indices('-').take(8).map(|(at, _)| format!("{}/{}", &name[..at], &name[at + 1..])).collect(),
        false => vec![name.to_owned()],
    };
    names.into_iter().map(|n| (n, version.to_owned())).collect()
}

/// `name@1.2.3@@@1`, with the registry between them if it is not the public one.
fn bun(folder: &str) -> Option<(&str, &str)> {
    let (name, rest) = folder.split_once('@').filter(|(name, _)| !name.is_empty())?;
    let version = rest.split("@@").next()?;
    version.starts_with(|c: char| c.is_ascii_digit()).then_some((name, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_cached_archives() {
        let all = |file| archive(file).into_iter().map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>();
        assert_eq!(all("lodash-npm-4.17.21-6382451519-eb835a2e51.zip"), ["lodash 4.17.21"]);
        assert_eq!(all("is-odd-npm-3.0.1-rc.1-6382451519-10c0.zip"), ["is-odd 3.0.1-rc.1"]);
        assert_eq!(all("@types-node-npm-1.0.0-0123456789-abcdef0123.zip"), ["@types/node 1.0.0"]);
        assert_eq!(all("@aws-sdk-core-npm-3.0.0-0123456789-abcdef0123.zip"), ["@aws/sdk-core 3.0.0", "@aws-sdk/core 3.0.0"]);
        for other in ["notes.zip", "a-npm-x.zip", "a-npm-1.0.0.tgz", ""] {
            assert!(all(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn names_of_buns_folders() {
        assert_eq!(bun("lodash@4.17.21@@@1"), Some(("lodash", "4.17.21")));
        assert_eq!(bun("a@1.0.0@@npm.example.com@@@1"), Some(("a", "1.0.0")));
        for other in ["lodash", "@scope", "a@latest", "@@1.0.0"] {
            assert_eq!(bun(other), None, "{other}");
        }
    }
}

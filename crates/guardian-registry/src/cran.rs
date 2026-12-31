//! R packages from CRAN: `cloud.r-project.org`, `cran.r-project.org` and RStudio's mirror `cran.rstudio.com`.
//!
//! The index of CRAN lists only the current version of each package, so there is no older one to fall back to. That is
//! why new versions do not wait unless the person asks for it, and why nothing is left out of the index: a download is
//! refused, or it is not.
//!
//! A download is dated by the `Last-Modified` of the file, which CRAN sets and does not document. A source archive
//! keeps it when it moves to the archive. Built packages are dated when they were built, which can be days later, and
//! again whenever they are built anew.

mod pins;
use crate::{Cache, Dates, Ecosystem, Installed, Listing, Open, Pin, Read, Registry, Request, address, text};
use serde::Deserialize;
use std::{cmp::Ordering, collections::BTreeMap};

pub struct Cran;

const HOSTS: [&str; 1] = ["cloud.r-project.org"];
const ALIASES: [(&str, &str); 2] = [("cran.r-project.org", "cloud.r-project.org"), ("cran.rstudio.com", "cloud.r-project.org")];
/// Real files are a few hundred KB.
const LARGEST: usize = 8 << 20;
const PINS: usize = 20_000;

/// Letters, numbers and dots, starting with a letter.
fn is_name(text: &str) -> bool {
    text.len() <= 128 && text.starts_with(|c: char| c.is_ascii_alphabetic()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
}

/// The numbers of a version, which `.` and `-` part alike.
fn numbers(version: &str) -> Option<Vec<&str>> {
    let parts: Vec<_> = version.split(['.', '-']).collect();
    parts.iter().all(|p| text::is_number(p)).then_some(parts)
}

/// `name_1.0-2`, from a file name without its ending.
fn split(stem: &str) -> Option<(&str, &str)> {
    let (name, version) = stem.split_once('_')?;
    (is_name(name) && Cran.is_version(version)).then_some((name, version))
}

/// Source archives, and built packages for macOS and Windows.
const ENDINGS: [&str; 3] = [".tar.gz", ".tgz", ".zip"];

#[derive(Deserialize)]
struct Lock {
    #[serde(rename = "Packages")]
    packages: BTreeMap<String, Locked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Locked {
    package: Option<String>,
    version: Option<String>,
    repository: Option<String>,
}

/// Whether a repository name stands for CRAN's packages: CRAN itself, or Posit's copy of it.
fn is_cran(repository: &str) -> bool {
    matches!(repository, "CRAN" | "RSPM" | "P3M")
}

fn pin(package: &str, version: &str) -> Option<Pin> {
    (is_name(package) && Cran.is_version(version)).then(|| Pin { package: package.into(), version: version.into() })
}

/// What an installed package says about itself.
fn described(body: &[u8]) -> Option<Pin> {
    let text = String::from_utf8_lossy(body);
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(str::trim);
    is_cran(field("Repository")?).then_some(())?;
    pin(field("Package")?, field("Version")?)
}

/// One `DESCRIPTION` below the folder of a library.
const fn library(folder: &'static str) -> Cache {
    Cache { folder, depth: 4, read: Read::Named("DESCRIPTION") }
}

impl Ecosystem for Cran {
    fn id(&self) -> &'static str {
        "cran"
    }
    fn name(&self) -> &'static str {
        "R"
    }
    fn osv(&self) -> &'static str {
        "CRAN"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &ALIASES
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["DESCRIPTION", "renv.lock"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        let (Some(&file), Some(&top)) = (parts.last(), parts.first()) else { return Request::Other };
        // The same hosts serve R itself and much else, which is not a package.
        let packages = matches!(top, "src" | "bin") && parts.contains(&"contrib");
        let Some(stem) = packages.then(|| ENDINGS.iter().find_map(|e| file.strip_suffix(e))).flatten() else {
            return Request::Other;
        };
        match split(stem) {
            Some((name, version)) => Request::Artifact { package: name.into(), version: version.into(), file: file.into() },
            None => Request::Unrecognized,
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        match (numbers(a), numbers(b)) {
            (Some(a), Some(b)) => {
                let longest = a.len().max(b.len());
                let at = |v: &[&str], i: usize| v.get(i).copied().unwrap_or("0").to_owned();
                (0..longest).map(|i| text::number(&at(&a, i), &at(&b, i))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
            }
            _ => text::dotted(a, b),
        }
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 128 && numbers(version).is_some_and(|n| n.len() >= 2)
    }
    // CRAN takes numbers only, and `-` in them is no sign of a preview.
    fn is_preview(&self, version: &str) -> bool {
        version.bytes().any(|b| b.is_ascii_alphabetic())
    }

    fn page(&self, package: &str, _version: &str) -> String {
        address("https://cran.r-project.org/web/packages", &[package, "index.html"])
    }
    // No list to read: every download tells its own date.
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    // The file itself is the one that tells.
    fn probe_path(&self, listing_path: &str, _package: &str, _version: &str) -> Option<String> {
        Some(listing_path.to_owned())
    }
    fn waits(&self) -> bool {
        false
    }

    fn parse(&self, _body: &[u8]) -> Option<Listing> {
        None
    }
    fn hide(&self, _body: &[u8], _hidden: &[bool]) -> Option<Vec<u8>> {
        None
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["renv.lock"]
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let Ok(lock) = serde_json::from_slice::<Lock>(body) else { return Vec::new() };
        let ours = lock.packages.into_values().filter(|p| p.repository.as_deref().is_some_and(is_cran));
        let mut pins: Vec<_> = ours.filter_map(|p| pin(&p.package?, &p.version?)).take(PINS).collect();
        pins.sort_unstable();
        pins
    }

    // The library of the person, `Library/R/arm64/4.5/library`.
    fn caches(&self) -> &'static [Cache] {
        const CACHES: [Cache; 1] = [library("Library/R")];
        &CACHES
    }
    // An administrator's R installs into itself.
    fn installed(&self) -> &'static [Installed] {
        const INSTALLED: [Installed; 2] = [
            Installed { place: "R", packages: library("/Library/Frameworks/R.framework/Versions") },
            Installed { place: "Homebrew R", packages: library("/opt/homebrew/lib/R") },
        ];
        &INSTALLED
    }
    fn cached(&self, _cache: &Cache, path: &str, body: &[u8]) -> Option<Pin> {
        let (folder, file) = path.rsplit_once('/')?;
        let pin = described(body).filter(|_| file == "DESCRIPTION")?;
        // Packages carry `DESCRIPTION` files of others, such as examples. Theirs is in a folder of their own name.
        (folder.rsplit('/').next() == Some(&pin.package)).then_some(pin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Cran, "cloud.r-project.org", path)
    }

    #[test]
    fn knows_package_files_and_leaves_the_rest_alone() {
        let file = |file: &str| Request::Artifact { package: "data.table".into(), version: "1.0-2".into(), file: file.into() };
        for (path, name) in [
            ("/src/contrib/data.table_1.0-2.tar.gz", "data.table_1.0-2.tar.gz"),
            ("/src/contrib/Archive/data.table/data.table_1.0-2.tar.gz", "data.table_1.0-2.tar.gz"),
            ("/src/contrib/4.6.0/Recommended/data.table_1.0-2.tar.gz", "data.table_1.0-2.tar.gz"),
            ("/bin/macosx/big-sur-arm64/contrib/4.5/data.table_1.0-2.tgz", "data.table_1.0-2.tgz"),
            ("/bin/windows/contrib/4.5/data.table_1.0-2.zip", "data.table_1.0-2.zip"),
        ] {
            assert_eq!(what(path), file(name), "{path}");
        }
        for pass in [
            "/src/contrib/PACKAGES",
            "/src/contrib/PACKAGES.rds",
            "/src/base/R-4/R-4.5.0.tar.gz",
            "/bin/macosx/big-sur-arm64/base/R-4.5.0-arm64.pkg",
            "/web/packages/jsonlite/index.html",
        ] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in [
            "/src/contrib//a_1.0.tar.gz",
            "/src/contrib/jsonlite.tar.gz",
            "/src/contrib/jsonlite_new.tar.gz",
            "/bin/windows/contrib/4.5/_1.0.zip",
        ] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
        for name in ["cran.r-project.org", "cran.rstudio.com"] {
            assert_eq!(crate::for_host(name).unwrap().1, "cloud.r-project.org");
        }
    }

    #[test]
    fn versions_are_ordered_as_r_orders_them() {
        let ordered = ["0.9", "1.0-1", "1.0.2", "1.0-10", "1.9.0", "1.10.0"];
        for pair in ordered.windows(2) {
            assert_eq!(Cran.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
        assert_eq!(Cran.compare("1.0-1", "1.0.1"), Ordering::Equal);
        assert_eq!(Cran.compare("1.0", "1.0.0"), Ordering::Equal);
        assert!(!Cran.is_preview("1.0-2"));
    }

    #[test]
    fn reads_the_lockfile_and_installed_packages() {
        let lock = br#"{"R":{"Version":"4.5.0"},"Packages":{"jsonlite":{"Package":"jsonlite","Version":"2.0.0","Source":"Repository","Repository":"CRAN"},"cli":{"Package":"cli","Version":"3.6.0","Repository":"RSPM"},"mine":{"Package":"mine","Version":"0.1.0","Source":"GitHub"},"S4Vectors":{"Package":"S4Vectors","Version":"0.40.0","Repository":"Bioconductor"}}}"#;
        let found: Vec<_> = Cran.locked("renv.lock", lock).into_iter().map(|p| (p.package, p.version)).collect();
        assert_eq!(found, [("cli".into(), "3.6.0".into()), ("jsonlite".into(), "2.0.0".into())] as [(String, String); 2]);
        let description = b"Package: jsonlite\nVersion: 2.0.0\nRepository: CRAN\n";
        let pin = Some(Pin { package: "jsonlite".into(), version: "2.0.0".into() });
        let cache = &Cran.caches()[0];
        assert_eq!(Cran.cached(cache, "arm64/4.5/library/jsonlite/DESCRIPTION", description), pin);
        assert_eq!(Cran.cached(cache, "arm64/4.5/library/other/DESCRIPTION", description), None);
        assert_eq!(Cran.cached(cache, "arm64/4.5/library/jsonlite/NAMESPACE", &[]), None);
        assert_eq!(Cran.cached(cache, "4.1/library/x/DESCRIPTION", b"Package: x\nVersion: 1.0\n"), None);
    }
}

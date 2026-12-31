//! Haskell packages from `hackage.haskell.org`, used by `cabal` and `stack`.
//!
//! The index of Hackage is signed, so nothing can be left out of it: a tool chooses a version from it, and the download
//! is refused or not.
//!
//! `stack` takes the files of a package in a snapshot from Casa, its own store at `casa.stackage.org`, and asks there for
//! them by checksum only, which tells nothing about the package. So Casa is refused: `stack` then fetches the archive
//! from Hackage, where it is checked.
//!
//! A download is dated by the `Last-Modified` of the archive, which Hackage sets and does not document. It is the time
//! of the upload, and a later change of the package description leaves it alone.

mod pins;
use crate::{Cache, Dates, Ecosystem, Listing, Open, Pin, Read, Registry, Request, address, text};
use std::cmp::Ordering;

pub struct Hackage;

const CASA: &str = "casa.stackage.org";
const HOSTS: [&str; 2] = ["hackage.haskell.org", CASA];
/// Where Hackage sends browsers for documentation and sources, which has the archives too.
const ALIASES: [(&str, &str); 1] = [("hackage-content.haskell.org", "hackage.haskell.org")];
/// Real lockfiles are a few hundred KB.
const LARGEST: usize = 8 << 20;
const PINS: usize = 20_000;

/// Words of letters and numbers with `-` between them.
fn is_name(text: &str) -> bool {
    let word = |w: &str| w.bytes().all(|b| b.is_ascii_alphanumeric()) && w.bytes().any(|b| b.is_ascii_alphabetic());
    text.len() <= 128 && text.split('-').all(word)
}

/// `name-1.0` at its last `-`: a word of a name is never a number.
fn split(id: &str) -> Option<(&str, &str)> {
    let (name, version) = id.rsplit_once('-')?;
    (is_name(name) && Hackage.is_version(version)).then_some((name, version))
}

/// The archive of `name-1.0`, asked for as a file of that name.
fn archive(file: &str) -> Request {
    match file.strip_suffix(".tar.gz").and_then(split) {
        Some((name, version)) => Request::Artifact { package: name.into(), version: version.into(), file: file.into() },
        None => Request::Unrecognized,
    }
}

fn pin(id: &str) -> Option<Pin> {
    split(id).map(|(name, version)| Pin { package: name.into(), version: version.into() })
}

/// `any.aeson ==2.2.3.0,` in `cabal.project.freeze`. Flags of a package stand in lines of their own.
fn frozen(entry: &str) -> Option<Pin> {
    let (name, version) = entry.split_once("==")?;
    let name = name.trim().rsplit('.').next()?;
    let version = version.trim();
    (is_name(name) && Hackage.is_version(version)).then(|| Pin { package: name.into(), version: version.into() })
}

impl Ecosystem for Hackage {
    fn id(&self) -> &'static str {
        "hackage"
    }
    fn name(&self) -> &'static str {
        "Haskell"
    }
    fn osv(&self) -> &'static str {
        "Hackage"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &ALIASES
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["cabal.project", "stack.yaml", "package.yaml"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(path, text)
    }

    // Its API, which is asked with `POST`. However a path is written, it is closed.
    fn refuses(&self, host: &str, _path: &str) -> bool {
        host == CASA
    }

    fn classify(&self, host: &str, path: &str) -> Request {
        if host == CASA {
            return Request::Other;
        }
        let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        match parts[..] {
            // Documentation comes packed the same way.
            [.., file] if file.ends_with("-docs.tar.gz") => Request::Other,
            // The index of all packages.
            [file] | ["package", file] if matches!(file, "00-index.tar.gz" | "01-index.tar.gz") => Request::Other,
            // Sends on to the next one.
            ["package", file] if file.ends_with(".tar.gz") => archive(file),
            ["package", folder, file] if file.ends_with(".tar.gz") => {
                let id = file.strip_suffix(".tar.gz").unwrap_or_default();
                let named = folder == id || split(id).is_some_and(|(name, _)| folder == name);
                if named { archive(file) } else { Request::Unrecognized }
            }
            ["packages", "archive", name, version, file] if file == format!("{name}-{version}.tar.gz") => archive(file),
            _ if path.ends_with(".tar.gz") => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    // As Haskell orders versions: `1.0` comes before `1.0.0`.
    fn compare(&self, a: &str, b: &str) -> Ordering {
        let numbers = |v: &str| v.split('.').all(text::is_number);
        if !numbers(a) || !numbers(b) {
            return text::dotted(a, b);
        }
        let (mut a, mut b) = (a.split('.'), b.split('.'));
        loop {
            match (a.next(), b.next()) {
                (Some(a), Some(b)) if text::number(a, b).is_eq() => {}
                (Some(a), Some(b)) => return text::number(a, b),
                (a, b) => return a.is_some().cmp(&b.is_some()),
            }
        }
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 128 && version.split('.').all(text::is_number)
    }
    // A Haskell version is numbers only.
    fn is_preview(&self, version: &str) -> bool {
        version.contains('-')
    }

    fn page(&self, package: &str, version: &str) -> String {
        address("https://hackage.haskell.org/package", &[&format!("{package}-{version}")])
    }
    // The index is signed: it is passed on as it is, and every download tells its own date.
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    // Where the archive is, and not only a way there, which has no date.
    fn probe_path(&self, _listing_path: &str, package: &str, version: &str) -> Option<String> {
        let id = format!("{package}-{version}");
        split(&id).map(|_| format!("/package/{id}/{id}.tar.gz"))
    }
    fn parse(&self, _body: &[u8]) -> Option<Listing> {
        None
    }
    fn hide(&self, _body: &[u8], _hidden: &[bool]) -> Option<Vec<u8>> {
        None
    }
    // `cabal` writes `http://hackage.haskell.org/` into its own settings, and follows a redirect.
    fn moves_to_https(&self) -> bool {
        true
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["cabal.project.freeze", "stack.yaml.lock"]
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(body);
        let mut pins: Vec<Pin> = if file == "stack.yaml.lock" {
            // `hackage: name-1.0@sha256:…,123`
            let ids = text.lines().filter_map(|l| l.trim().trim_start_matches("- ").strip_prefix("hackage:"));
            ids.filter_map(|id| pin(id.split('@').next()?.trim())).take(PINS).collect()
        } else {
            let entries = text.lines().flat_map(|l| l.trim().trim_start_matches("constraints:").split(','));
            entries.filter_map(frozen).take(PINS).collect()
        };
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    // Of `cabal`, in its usual place and in that of the XDG folders. `stack` keeps packages in a database.
    fn caches(&self) -> &'static [Cache] {
        const fn cache(folder: &'static str) -> Cache {
            Cache { folder, depth: 2, read: Read::Nothing }
        }
        const CACHES: [Cache; 2] = [cache(".cabal/packages/hackage.haskell.org"), cache(".cache/cabal/packages/hackage.haskell.org")];
        &CACHES
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        let mut parts = path.split('/');
        let (name, version, file) = (parts.next()?, parts.next()?, parts.next()?);
        let pin = pin(file.strip_suffix(".tar.gz")?)?;
        (parts.next().is_none() && pin.package == name && pin.version == version).then_some(pin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Hackage, "hackage.haskell.org", path)
    }

    #[test]
    fn knows_every_path_to_an_archive() {
        let found =
            Request::Artifact { package: "aeson-pretty".into(), version: "0.8.10".into(), file: "aeson-pretty-0.8.10.tar.gz".into() };
        for path in [
            "/package/aeson-pretty-0.8.10.tar.gz",
            "/package/aeson-pretty-0.8.10/aeson-pretty-0.8.10.tar.gz",
            "/package/aeson-pretty/aeson-pretty-0.8.10.tar.gz",
            "/packages/archive/aeson-pretty/0.8.10/aeson-pretty-0.8.10.tar.gz",
        ] {
            assert_eq!(what(path), found, "{path}");
        }
        for pass in [
            "/01-index.tar.gz",
            "/timestamp.json",
            "/package/aeson-2.2.3.0",
            "/package/aeson-2.2.3.0/aeson.cabal",
            "/package/aeson-2.2.3.0/aeson-2.2.3.0-docs.tar.gz",
        ] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in [
            "//package/aeson-2.2.3.0.tar.gz",
            "/package/aeson.tar.gz",
            "/package/aeson/aeson.tar.gz",
            "/package/other-1.0/aeson-2.2.3.0.tar.gz",
            "/package/aeson-2.2.3.0/candidate/aeson-2.2.3.0.tar.gz",
        ] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
        assert!(Hackage.refuses(CASA, "/v1/pull") && !Hackage.refuses("hackage.haskell.org", "/package/a-1.0.tar.gz"));
        assert_eq!(crate::for_host("hackage-content.haskell.org").unwrap().1, "hackage.haskell.org");
        assert_eq!(Hackage.probe_path("", "aeson", "2.2.3.0").unwrap(), "/package/aeson-2.2.3.0/aeson-2.2.3.0.tar.gz");
    }

    #[test]
    fn versions_are_ordered_as_haskell_orders_them() {
        let ordered = ["0.9", "1", "1.0", "1.0.0", "1.0.1", "1.9", "1.10"];
        for pair in ordered.windows(2) {
            assert_eq!(Hackage.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
        assert_eq!(Hackage.compare("1.010", "1.10"), Ordering::Equal);
    }

    fn found(file: &str, body: &str) -> Vec<(String, String)> {
        Hackage.locked(file, body.as_bytes()).into_iter().map(|p| (p.package, p.version)).collect()
    }
    fn pair(package: &str, version: &str) -> (String, String) {
        (package.into(), version.into())
    }

    #[test]
    fn reads_lockfiles_and_the_cache() {
        let freeze = "active-repositories: hackage.haskell.org:merge\nconstraints: any.aeson ==2.2.3.0,\n             aeson +ordered-keymap,\n             setup.any.base-compat ==0.14.1,\n             any.z ==1\nindex-state: hackage.haskell.org 2026-12-31T00:00:00Z\n";
        assert_eq!(found("cabal.project.freeze", freeze), [pair("aeson", "2.2.3.0"), pair("base-compat", "0.14.1"), pair("z", "1")]);
        let lock = "packages:\n- completed:\n    hackage: acme-missiles-0.3@sha256:2ba66a092a32593880a87fb00f3213762d7bca65a687d45965778deb8694c5d1,613\n    pantry-tree:\n      sha256: 0\n  original:\n    hackage: acme-missiles-0.3\nsnapshots: []\n";
        assert_eq!(found("stack.yaml.lock", lock), [pair("acme-missiles", "0.3")]);
        let cache = &Hackage.caches()[0];
        assert_eq!(Hackage.cached(cache, "split/0.2.5/split-0.2.5.tar.gz", b""), pin("split-0.2.5"));
        assert_eq!(Hackage.cached(cache, "split/0.2.5/split-0.2.4.tar.gz", b""), None);
    }
}

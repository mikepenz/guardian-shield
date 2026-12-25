//! Homebrew: ready-made packages, called bottles, and apps, called casks (see [`cask`]).
//!
//! They come from a server that is known for container images. A bottle is asked for by its checksum alone. Before that,
//! Homebrew always reads a manifest, which says what version has this checksum and since when it is there. The list of
//! formulae itself is signed, and Homebrew cannot install older versions, so nothing is hidden from it.

mod cask;
mod version;

use crate::{Algorithm, Cache, Content, Ecosystem, Installed, Listed, Listing, Outside, Pin, Proof, Read, Registry, Request, text};
use serde::Deserialize;
use std::cmp::Ordering;

pub struct Homebrew;

const HOST: &str = "ghcr.io";

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    annotations: Notes,
    /// One per system in the manifest of a version.
    #[serde(default)]
    manifests: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    annotations: Notes,
}

#[derive(Deserialize, Default)]
struct Notes {
    #[serde(rename = "org.opencontainers.image.version")]
    version: Option<String>,
    #[serde(rename = "org.opencontainers.image.created")]
    created: Option<String>,
    #[serde(rename = "sh.brew.bottle.digest")]
    digest: Option<String>,
}

/// On Apple's processors, and on those of Intel.
const INSTALLED: &[Installed] = &[
    installed("/opt/homebrew", "/opt/homebrew/Cellar"),
    installed("/usr/local", "/usr/local/Cellar"),
    installed("/opt/homebrew", "/opt/homebrew/Caskroom"),
    installed("/usr/local", "/usr/local/Caskroom"),
];

const fn installed(place: &'static str, folder: &'static str) -> Installed {
    Installed { place, packages: Cache { folder, depth: 2, read: Read::Named("INSTALL_RECEIPT.json") } }
}

/// What Homebrew notes about each package it installed.
#[derive(Deserialize)]
struct Receipt {
    source: Option<Source>,
}

#[derive(Deserialize)]
struct Source {
    tap: Option<String>,
    /// Only apps note it here. For the others it is the name of the folder.
    version: Option<serde_json::Value>,
}

/// The name for a formula of a collection. Homebrew's own needs none.
fn named(tap: &str, formula: &str) -> String {
    if tap == "homebrew/core" { formula.to_owned() } else { format!("{tap}/{formula}") }
}

fn is_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Ecosystem for Homebrew {
    fn id(&self) -> &'static str {
        "homebrew"
    }
    fn name(&self) -> &'static str {
        "Homebrew"
    }
    fn osv(&self) -> &'static str {
        "Homebrew"
    }
    fn advisory_file(&self) -> Option<&'static str> {
        Some("https://formulae.brew.sh/api/advisories.json")
    }
    /// Such as `BREW-jq-CVE-2026-1234`: what Homebrew says about a problem that was reported elsewhere.
    fn advisory_page(&self, id: &str) -> String {
        let from = |start: &str| id.find(&format!("-{start}")).map(|i| &id[i + 1..]);
        match (from("CVE-"), from("GHSA-").or(from("OSV-")).or(from("HSEC-"))) {
            (Some(cve), _) => crate::address("https://nvd.nist.gov/vuln/detail", &[cve]),
            (_, Some(other)) => crate::address("https://osv.dev/vulnerability", &[other]),
            _ => "https://github.com/Homebrew/advisory-database".into(),
        }
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[HOST]
    }
    fn only_for(&self, _host: &str) -> Option<&'static str> {
        Some("/Homebrew/vendor/portable-ruby/")
    }
    fn waits(&self) -> bool {
        false
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["Brewfile"]
    }

    fn page(&self, package: &str, _version: &str) -> String {
        if let Some(app) = cask::page(package) {
            return app;
        }
        match package.split('/').collect::<Vec<_>>()[..] {
            // Whoever has a collection of their own keeps it in a repository with this name.
            [owner, tap, _] => crate::address("https://github.com", &[owner, &format!("homebrew-{tap}")]),
            _ => crate::address("https://formulae.brew.sh/formula", &[package]),
        }
    }

    fn compare(&self, a: &str, b: &str) -> Ordering {
        version::compare(a, b)
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path[1..].split('/').collect();
        let ["v2", owner, tap, name @ .., kind @ ("manifests" | "blobs"), wanted] = &parts[..] else { return Request::Other };
        if name.is_empty() || wanted.is_empty() {
            return Request::Unrecognized;
        }
        // `python@3.12` is written with a slash there.
        let name = name.join("@");
        let package = named(&format!("{owner}/{tap}"), &name);
        match (*kind, wanted.strip_prefix("sha256:")) {
            ("manifests", _) => Request::Contents { package },
            // The version is known once the manifest was read.
            (_, Some(digest)) if is_digest(digest) => Request::Artifact { package, version: digest[..12].into(), file: digest.into() },
            _ => Request::Unrecognized,
        }
    }

    fn contents(&self, body: &[u8]) -> Vec<Content> {
        let Ok(m) = serde_json::from_slice::<Manifest>(body) else { return Vec::new() };
        let whole = &m.annotations;
        let parts = m.manifests.iter().map(|p| &p.annotations).chain([whole]);
        parts
            .filter_map(|n| {
                Some(Content {
                    file: n.digest.clone().filter(|d| is_digest(d))?,
                    version: n.version.as_ref().or(whole.version.as_ref()).filter(|v| !v.is_empty())?.clone(),
                    published: n.created.as_deref().or(whole.created.as_deref()).and_then(text::rfc3339)?,
                })
            })
            .collect()
    }

    fn named_by_checksum(&self, file: &str) -> Option<Proof> {
        Some(Proof { algorithm: Algorithm::Sha256, digest: text::hex(file)?, signature: None })
    }

    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn parse(&self, _body: &[u8]) -> Option<Listing> {
        None
    }
    fn hide(&self, _body: &[u8], _hidden: &[bool]) -> Option<Vec<u8>> {
        None
    }

    fn caches(&self) -> &'static [Cache] {
        &[Cache { folder: "Library/Caches/Homebrew/downloads", depth: 0, read: Read::Nothing }]
    }

    fn installed(&self) -> &'static [Installed] {
        INSTALLED
    }

    fn outside(&self) -> Option<&'static Outside> {
        Some(&cask::OUTSIDE)
    }
    fn is_outside(&self, package: &str) -> bool {
        cask::is(package)
    }
    fn listed(&self, body: &[u8]) -> Vec<Listed> {
        cask::listed(body)
    }
    fn downloaded(&self, name: &str, installed: &[Pin]) -> Option<Pin> {
        cask::downloaded(name, installed)
    }

    /// A download, such as `…--libtiff--4.7.2.arm64_tahoe.bottle.2.tar.gz` after a checksum of the address, or an
    /// installed version, such as `libtiff/4.7.2/INSTALL_RECEIPT.json`.
    fn cached(&self, cache: &Cache, path: &str, body: &[u8]) -> Option<Pin> {
        if cache.folder.ends_with("Caskroom") {
            return cask::installed(path, body);
        }
        if cache.read != Read::Nothing {
            let (formula, version) = path.strip_suffix("/INSTALL_RECEIPT.json")?.split_once('/')?;
            let tap = serde_json::from_slice::<Receipt>(body).ok()?.source.and_then(|s| s.tap);
            return Some(Pin { package: named(tap.as_deref().unwrap_or("homebrew/core"), formula), version: version.into() });
        }
        let (_, name) = path.split_once("--")?;
        let (package, rest) = name.split_once("--")?;
        let (version, _system) = rest.strip_suffix(".tar.gz")?.rsplit_once(".bottle")?.0.rsplit_once('.')?;
        (!package.is_empty() && !version.is_empty()).then(|| Pin { package: package.into(), version: version.into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify;

    const A: &str = "d048dd4c28d867e939065a3bc8209f37e2a5be3e2c18d18c8c7da8f4d1629a4a";
    const B: &str = "30137e8a68ffb92bc8e16494f1509f0c08b404cae8a0842e15b63f46e4baf028";

    #[test]
    fn reads_what_brew_asks_for() {
        let bottle = |package: &str| Request::Artifact { package: package.into(), version: A[..12].into(), file: A.into() };
        for (path, expected) in [
            ("/v2/homebrew/core/jq/manifests/1.8.2".to_owned(), Request::Contents { package: "jq".into() }),
            (format!("/v2/homebrew/core/python/3.12/manifests/sha256:{B}"), Request::Contents { package: "python@3.12".into() }),
            (format!("/v2/homebrew/core/jq/blobs/sha256:{A}"), bottle("jq")),
            (format!("/v2/someone/tap/tool/blobs/sha256:{A}?x=1"), bottle("someone/tap/tool")),
            ("/v2/homebrew/core/jq/blobs/sha256:123".into(), Request::Unrecognized),
            (format!("/v2/homebrew/core/blobs/sha256:{A}"), Request::Unrecognized),
            (format!("/v2/homebrew/core/jq/../a/blobs/sha256:{A}"), Request::Unrecognized),
            ("/token?scope=x".into(), Request::Other),
            ("/v2/".into(), Request::Other),
        ] {
            assert_eq!(classify(&Homebrew, HOST, &path), expected, "{path}");
        }
    }

    #[test]
    fn a_manifest_tells_the_versions() {
        let published = text::rfc3339("2026-06-20T15:46:58Z").unwrap();
        let content = |file: &str| Content { file: file.into(), version: "1.8.2".into(), published };
        let whole = format!(
            r#"{{"schemaVersion":2,"manifests":[{{"digest":"sha256:x","annotations":{{"org.opencontainers.image.ref.name":"1.8.2.arm64_linux","sh.brew.bottle.digest":"{A}"}}}},
              {{"annotations":{{"sh.brew.bottle.digest":"{B}"}}}},{{"annotations":{{"sh.brew.bottle.digest":"../x"}}}},{{}}],
              "annotations":{{"org.opencontainers.image.created":"2026-06-20T15:46:58Z","org.opencontainers.image.version":"1.8.2"}}}}"#
        );
        assert_eq!(Homebrew.contents(whole.as_bytes()), [content(A), content(B)]);
        let one = format!(
            r#"{{"layers":[],"annotations":{{"org.opencontainers.image.created":"2026-06-20T15:46:58Z","org.opencontainers.image.version":"1.8.2","sh.brew.bottle.digest":"{A}"}}}}"#
        );
        assert_eq!(Homebrew.contents(one.as_bytes()), [content(A)]);
        assert!(Homebrew.contents(br#"{"annotations":3}"#).is_empty());
    }

    #[test]
    fn reads_the_cache_and_orders_versions() {
        let cached = |name: &str| Homebrew.cached(&Homebrew.caches()[0], &format!("{A}--{name}"), b"").map(|p| (p.package, p.version));
        let pin = |p: &str, v: &str| Some((p.to_owned(), v.to_owned()));
        assert_eq!(cached("openjdk@21--21.0.13.1.arm64_golden_gate.bottle.tar.gz"), pin("openjdk@21", "21.0.13.1"));
        assert_eq!(cached("libtiff--4.7.2.arm64_golden_gate.bottle.2.tar.gz"), pin("libtiff", "4.7.2"));
        assert_eq!(cached("libtiff-4.7.2-2.bottle_manifest.json"), None);
        assert_eq!(cached("tart.tar.gz"), None);
        let installed =
            |path: &str, body: &str| Homebrew.cached(&INSTALLED[0].packages, path, body.as_bytes()).map(|p| (p.package, p.version));
        assert_eq!(installed("jq/1.8.2_1/INSTALL_RECEIPT.json", r#"{"source":{"tap":"homebrew/core"},"time":1}"#), pin("jq", "1.8.2_1"));
        assert_eq!(installed("tool/2/INSTALL_RECEIPT.json", r#"{"source":{"tap":"someone/tap"}}"#), pin("someone/tap/tool", "2"));
        assert_eq!(installed("jq/1.8.2/README.md", ""), None);
        for (id, page) in [
            ("BREW-jq-CVE-2026-1", "https://nvd.nist.gov/vuln/detail/CVE-2026-1"),
            ("BREW-mcp-GHSA-a-b-c", "https://osv.dev/vulnerability/GHSA-a-b-c"),
            ("BREW-abcde-CPANSA-Mojolicious-2021-02", "https://github.com/Homebrew/advisory-database"),
        ] {
            assert_eq!(Homebrew.advisory_page(id), page);
        }
        assert_eq!(Homebrew.page("jq", "1.8.2"), "https://formulae.brew.sh/formula/jq");
        assert_eq!(Homebrew.page("a/b/c", "1"), "https://github.com/a/homebrew-b");
    }
}

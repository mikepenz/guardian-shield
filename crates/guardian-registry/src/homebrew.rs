//! Homebrew: ready-made packages, called bottles.
//!
//! They come from a server that is known for container images. A bottle is asked for by its checksum alone. Before that,
//! Homebrew always reads a manifest, which says what version has this checksum and since when it is there. The list of
//! formulae itself is signed, and Homebrew cannot install older versions, so nothing is hidden from it.

use crate::{Algorithm, Cache, Content, Ecosystem, Listing, Pin, Proof, Read, Registry, Request, text};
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

fn is_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Ecosystem for Homebrew {
    fn id(&self) -> &'static str { "homebrew" }
    fn name(&self) -> &'static str { "Homebrew" }
    fn osv(&self) -> &'static str { "" }
    fn hosts(&self) -> &'static [&'static str] { &[HOST] }
    fn only_for(&self, _host: &str) -> Option<&'static str> { Some("/Homebrew/vendor/portable-ruby/") }
    fn waits(&self) -> bool { false }
    fn registries(&self) -> &'static [Registry] { &[] }
    fn manifests(&self) -> &'static [&'static str] { &["Brewfile"] }

    fn page(&self, package: &str, _version: &str) -> String {
        match package.split('/').collect::<Vec<_>>()[..] {
            // Whoever has a collection of their own keeps it in a repository with this name.
            [owner, tap, _] => crate::address("https://github.com", &[owner, &format!("homebrew-{tap}")]),
            _ => crate::address("https://formulae.brew.sh/formula", &[package]),
        }
    }

    /// Numbers count as numbers, and more parts are newer, such as the `_1` of a formula that was changed.
    fn compare(&self, a: &str, b: &str) -> Ordering {
        let parts = |s: &str| -> Vec<(u64, String)> {
            let parts = s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| !p.is_empty());
            parts.map(|p| p.parse().map_or_else(|_| (0, p.to_owned()), |n| (n, String::new()))).collect()
        };
        parts(a).cmp(&parts(b))
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path[1..].split('/').collect();
        let ["v2", owner, tap, name @ .., kind @ ("manifests" | "blobs"), wanted] = &parts[..] else { return Request::Other };
        if name.is_empty() || wanted.is_empty() {
            return Request::Unrecognized;
        }
        // `python@3.12` is written with a slash there.
        let name = name.join("@");
        let package = if (*owner, *tap) == ("homebrew", "core") { name } else { format!("{owner}/{tap}/{name}") };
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

    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> { None }
    fn parse(&self, _body: &[u8]) -> Option<Listing> { None }
    fn hide(&self, _body: &[u8], _hidden: &[bool]) -> Option<Vec<u8>> { None }

    fn caches(&self) -> &'static [Cache] { &[Cache { folder: "Library/Caches/Homebrew/downloads", depth: 0, read: Read::Nothing }] }

    /// Such as `…--libtiff--4.7.2.arm64_tahoe.bottle.2.tar.gz`, after a checksum of the address.
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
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
        let one = format!(r#"{{"layers":[],"annotations":{{"org.opencontainers.image.created":"2026-06-20T15:46:58Z","org.opencontainers.image.version":"1.8.2","sh.brew.bottle.digest":"{A}"}}}}"#);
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
        assert_eq!(Homebrew.compare("4.1.1_2", "4.1.1"), Ordering::Greater);
        assert_eq!(Homebrew.compare("20260817.0", "20260901.0"), Ordering::Less);
        assert_eq!(Homebrew.page("jq", "1.8.2"), "https://formulae.brew.sh/formula/jq");
        assert_eq!(Homebrew.page("a/b/c", "1"), "https://github.com/a/homebrew-b");
    }
}

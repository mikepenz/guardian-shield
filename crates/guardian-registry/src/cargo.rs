//! crates.io: sparse index and crate downloads.

use crate::{Algorithm, Ecosystem, Listing, Proof, Registry, Release, Request, text};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering};

pub struct Cargo;

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow)]
    vers: Cow<'a, str>,
    #[serde(borrow)]
    cksum: Cow<'a, str>,
    #[serde(borrow)]
    pubtime: Option<Cow<'a, str>>,
}

/// One JSON object per line and version.
fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split_inclusive(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty())
}

impl Ecosystem for Cargo {
    fn id(&self) -> &'static str { "cargo" }
    fn name(&self) -> &'static str { "Cargo" }
    fn osv(&self) -> &'static str { "crates.io" }
    fn hosts(&self) -> &'static [&'static str] { &["index.crates.io", "static.crates.io"] }
    fn page(&self, package: &str, version: &str) -> String { crate::address("https://crates.io/crates", &[package, version]) }
    fn manifests(&self) -> &'static [&'static str] { &["Cargo.toml"] }
    fn normalize(&self, package: &str) -> String { package.to_ascii_lowercase() }
    fn compare(&self, a: &str, b: &str) -> Ordering { text::semver(a, b) }

    fn classify(&self, host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path[1..].split('/').collect();
        if host == "index.crates.io" {
            return match parts[..] {
                ["config.json"] => Request::Other,
                ["1" | "2", name] | ["3", _, name] | [_, _, name] if !name.is_empty() => Request::Listing { package: self.normalize(name), checksum: None },
                _ => Request::Unrecognized,
            };
        }
        let version = match parts[..] {
            ["crates", _, version, "download"] => Some(version),
            ["crates", name, file] => file.strip_prefix(name).and_then(|f| f.strip_prefix('-')).and_then(|f| f.strip_suffix(".crate")),
            _ => None,
        };
        match version {
            Some(v) if !v.is_empty() => Request::Artifact { package: self.normalize(parts[1]), version: v.into(), file: format!("{}-{v}.crate", parts[1]) },
            _ => Request::Unrecognized,
        }
    }

    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        let p = package;
        let path = match p.len() {
            0 => return None,
            _ if !p.is_ascii() => return None,
            1 => format!("/1/{p}"),
            2 => format!("/2/{p}"),
            3 => format!("/3/{}/{p}", &p[..1]),
            _ => format!("/{}/{}/{p}", &p[..2], &p[2..4]),
        };
        Some(("index.crates.io", path))
    }

    fn registries(&self) -> &'static [Registry] { &[Registry { name: "crates.io", hosts: &["index.crates.io", "static.crates.io"] }] }
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        matches!(crate::classify(self, host, path), Request::Listing { .. }).then(|| path[1..].to_owned())
    }
    fn mirror_index(&self, _package: &str) -> Option<String> { Some("config.json".into()) }

    fn mirror_file(&self, index: &[u8], version: &str, file: &str) -> Option<String> {
        #[derive(Deserialize)]
        struct Config { dl: String }
        let dl = serde_json::from_slice::<Config>(index).ok()?.dl;
        let name = file.strip_suffix(".crate")?.strip_suffix(version)?.strip_suffix('-')?;
        if dl.contains("{sha256-checksum}") {
            return None;
        }
        if !["{crate}", "{version}", "{prefix}", "{lowerprefix}"].iter().any(|m| dl.contains(m)) {
            return Some(format!("{}/{name}/{version}/download", dl.trim_end_matches('/')));
        }
        let prefix = |name: &str| self.listing_url(name).and_then(|(_, p)| Some(p[1..].rsplit_once('/')?.0.to_owned()));
        Some(dl.replace("{crate}", name).replace("{version}", version).replace("{prefix}", &prefix(name)?).replace("{lowerprefix}", &prefix(&name.to_ascii_lowercase())?))
    }

    fn constant(&self, host: &str, path: &str) -> Option<&'static str> {
        (host == "index.crates.io" && path == "/config.json").then_some(r#"{"dl":"https://static.crates.io/crates","api":"https://crates.io"}"#)
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let releases = lines(body).map(|l| {
            let l: Line = serde_json::from_slice(l).ok()?;
            Some(Release { published: l.pubtime.as_deref().and_then(text::rfc3339), version: l.vers.into_owned(), file: None })
        });
        Some(Listing { last_change: None, releases: releases.collect::<Option<_>>()? })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        Some(lines(body).zip(hidden).filter(|(_, h)| !**h).flat_map(|(l, _)| l).copied().collect())
    }

    fn proof(&self, listing: &[u8], version: &str, _file: &str) -> Option<Proof> {
        let line = lines(listing).filter_map(|l| serde_json::from_slice::<Line>(l).ok()).find(|l| l.vers == version)?;
        Some(Proof { algorithm: Algorithm::Sha256, digest: text::hex(&line.cksum)?, signature: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        let c = |h, p| crate::classify(&Cargo, h, p);
        assert_eq!(c("index.crates.io", "/se/rd/serde"), Request::Listing { package: "serde".into(), checksum: None });
        assert_eq!(c("index.crates.io", "/3/s/syn"), Request::Listing { package: "syn".into(), checksum: None });
        assert_eq!(c("index.crates.io", "/config.json"), Request::Other);
        for p in ["/crates/Inflector/0.11.4/download", "/crates/Inflector/Inflector-0.11.4.crate"] {
            assert_eq!(c("static.crates.io", p), Request::Artifact { package: "inflector".into(), version: "0.11.4".into(), file: "Inflector-0.11.4.crate".into() });
        }
        assert_eq!(c("static.crates.io", "/other"), Request::Unrecognized);
        assert_eq!(Cargo.listing_url("serde").unwrap().1, "/se/rd/serde");
        assert_eq!(Cargo.listing_url("syn").unwrap().1, "/3/s/syn");
    }

    #[test]
    fn hides_lines() {
        let body = b"{\"name\":\"a\",\"vers\":\"1.0.0\",\"cksum\":\"00ff\",\"pubtime\":\"2024-01-01T00:00:00Z\"}\n{\"name\":\"a\",\"vers\":\"1.1.0\",\"cksum\":\"01\"}\n";
        let l = Cargo.parse(body).unwrap();
        assert_eq!((l.releases[0].published, l.releases[1].published), (Some(1_704_067_200), None));
        assert_eq!(Cargo.hide(body, &[false, true]).unwrap(), body[..body.iter().position(|b| *b == b'\n').unwrap() + 1]);
        assert_eq!(Cargo.proof(body, "1.0.0", "").unwrap().digest, [0, 255]);
    }
}

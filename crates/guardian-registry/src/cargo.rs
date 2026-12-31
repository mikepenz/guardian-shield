//! crates.io: sparse index and crate downloads.

mod repositories;

mod pins;
use crate::{
    Address, Algorithm, Cache, Ecosystem, Listing, Open, Pin, Proof, Read, Registry, Release, Request,
    json::{self, Entries, Writer},
    text,
};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering};

pub struct Cargo;

/// How `Cargo.lock` names crates.io, with the Git index and with the sparse one.
const CRATES_IO: [&str; 2] = ["registry+https://github.com/rust-lang/crates.io-index", "sparse+https://index.crates.io/"];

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
    fn id(&self) -> &'static str {
        "cargo"
    }
    fn name(&self) -> &'static str {
        "Cargo"
    }
    fn osv(&self) -> &'static str {
        "crates.io"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["index.crates.io", "static.crates.io"]
    }
    fn page(&self, package: &str, version: &str) -> String {
        crate::address("https://crates.io/crates", &[package, version])
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["Cargo.toml"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }
    fn normalize(&self, package: &str) -> String {
        package.to_ascii_lowercase()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::semver(a, b)
    }

    fn classify(&self, host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path[1..].split('/').collect();
        if host == "index.crates.io" {
            return match parts[..] {
                ["config.json"] => Request::Other,
                ["1" | "2", name] | ["3", _, name] | [_, _, name] if !name.is_empty() => {
                    Request::Listing { package: self.normalize(name), checksum: None }
                }
                _ => Request::Unrecognized,
            };
        }
        let version = match parts[..] {
            ["crates", _, version, "download"] => Some(version),
            ["crates", name, file] => file.strip_prefix(name).and_then(|f| f.strip_prefix('-')).and_then(|f| f.strip_suffix(".crate")),
            _ => None,
        };
        match version {
            Some(v) if !v.is_empty() => {
                Request::Artifact { package: self.normalize(parts[1]), version: v.into(), file: format!("{}-{v}.crate", parts[1]) }
            }
            _ => Request::Unrecognized,
        }
    }

    /// Either `…/name/version/download`, as most servers have it, or `…/name-version.crate`.
    fn file_anywhere(&self, path: &str) -> Option<Request> {
        let parts: Vec<&str> = path.split('/').collect();
        let path = match parts[..] {
            [.., name, version, "download"] => format!("/crates/{name}/{version}/download"),
            [.., name, file] if file.ends_with(".crate") => format!("/crates/{name}/{file}"),
            _ => return None,
        };
        let found = self.classify("static.crates.io", &path);
        matches!(found, Request::Artifact { .. }).then_some(found)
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

    fn registries(&self) -> &'static [Registry] {
        &[Registry { name: "crates.io", hosts: &["index.crates.io", "static.crates.io"] }]
    }
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        matches!(crate::classify(self, host, path), Request::Listing { .. }).then(|| path[1..].to_owned())
    }
    fn mirror_index(&self, _package: &str) -> Option<String> {
        Some("config.json".into())
    }

    fn mirror_file(&self, index: &[u8], version: &str, file: &str) -> Option<String> {
        #[derive(Deserialize)]
        struct Config {
            dl: String,
        }
        let dl = serde_json::from_slice::<Config>(index).ok()?.dl;
        let name = file.strip_suffix(".crate")?.strip_suffix(version)?.strip_suffix('-')?;
        if dl.contains("{sha256-checksum}") {
            return None;
        }
        if !["{crate}", "{version}", "{prefix}", "{lowerprefix}"].iter().any(|m| dl.contains(m)) {
            return Some(format!("{}/{name}/{version}/download", dl.trim_end_matches('/')));
        }
        let prefix = |name: &str| self.listing_url(name).and_then(|(_, p)| Some(p[1..].rsplit_once('/')?.0.to_owned()));
        Some(
            dl.replace("{crate}", name)
                .replace("{version}", version)
                .replace("{prefix}", &prefix(name)?)
                .replace("{lowerprefix}", &prefix(&name.to_ascii_lowercase())?),
        )
    }

    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[("_cargo", "index.crates.io"), ("_crates", "static.crates.io")]
    }
    /// Only the index says where the files are, in its `config.json`.
    fn relink(&self, body: &[u8], link: &dyn Fn(&str) -> Option<String>) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let dl = link(&json::string(doc.get("dl")?)?)?;
        let mut out = Vec::with_capacity(body.len() + dl.len());
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            if key == "dl" {
                serde_json::to_writer(w.key(key), &dl).ok()?;
            } else {
                w.raw(key, value);
            }
        }
        w.close();
        Some(out)
    }

    fn constant(&self, host: &str, path: &str) -> Option<&'static str> {
        (host == "index.crates.io" && path == "/config.json")
            .then_some(r#"{"dl":"https://static.crates.io/crates","api":"https://crates.io"}"#)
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

    fn proof(&self, listing: &[u8], _package: &str, version: &str, _file: &str) -> Option<Proof> {
        let mention = text::Mention::of(version);
        let line =
            lines(listing).filter(|l| mention.in_(l)).filter_map(|l| serde_json::from_slice::<Line>(l).ok()).find(|l| l.vers == version)?;
        Some(Proof { algorithm: Algorithm::Sha256, digest: text::hex(&line.cksum)?, signature: None })
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["Cargo.lock"]
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        let (mut pins, mut entry) = (Vec::new(), None::<[&str; 3]>);
        // The extra table at the end closes the last package.
        for line in std::str::from_utf8(body).unwrap_or_default().lines().chain(["["]) {
            if line.starts_with('[') {
                if let Some([name, version, source]) = entry.take()
                    && CRATES_IO.contains(&source)
                    && !name.is_empty()
                    && !version.is_empty()
                {
                    pins.push(Pin { package: self.normalize(name), version: String::from(version) });
                }
                entry = (line.trim_end() == "[[package]]").then_some([""; 3]);
            } else if let Some(entry) = &mut entry
                && let Some((key, value)) = line.split_once(" = ")
                && let Some(i) = ["name", "version", "source"].iter().position(|k| *k == key)
            {
                entry[i] = value.trim_end().trim_matches('"');
            }
        }
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    fn hidden_settings(&self) -> &'static [&'static str] {
        repositories::FILES
    }
    fn home_settings(&self) -> &'static [&'static str] {
        repositories::FILES
    }
    fn repositories(&self, file: &str, body: &[u8]) -> Vec<Address> {
        repositories::repositories(file, body)
    }

    fn caches(&self) -> &'static [Cache] {
        &[Cache { folder: ".cargo/registry/cache", depth: 1, read: Read::Nothing }]
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        let (index, file) = path.split_once('/')?;
        // Other registries have folders here too. The second name is crates.io through Git.
        if !index.starts_with("index.crates.io-") && index != "github.com-1ecc6299db9ec823" {
            return None;
        }
        let file = file.strip_suffix(".crate").filter(|f| !f.contains('/'))?;
        // Names and versions can both have hyphens, as in `a-1-2.0.0-rc.1`.
        let (at, _) = file.match_indices('-').find(|(i, _)| semver::Version::parse(&file[i + 1..]).is_ok())?;
        (at > 0).then(|| Pin { package: self.normalize(&file[..at]), version: file[at + 1..].into() })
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
            assert_eq!(
                c("static.crates.io", p),
                Request::Artifact { package: "inflector".into(), version: "0.11.4".into(), file: "Inflector-0.11.4.crate".into() }
            );
        }
        assert_eq!(c("static.crates.io", "/other"), Request::Unrecognized);
        assert_eq!(Cargo.listing_url("serde").unwrap().1, "/se/rd/serde");
        assert_eq!(Cargo.listing_url("syn").unwrap().1, "/3/s/syn");
    }

    #[test]
    fn the_proof_is_found_however_the_version_is_written() {
        let sum = |c: char| c.to_string().repeat(64);
        let doc = format!(
            "{{\"vers\":\"1.0.0\",\"cksum\":\"{}\"}}\n{{\"vers\":\"1.1\\u002e0\",\"cksum\":\"{}\"}}\n{{\"vers\":\"2.0.0\",\"cksum\":\"{}\",\"deps\":[\"1.2.0\"]}}\n",
            sum('a'),
            sum('b'),
            sum('c')
        );
        let digest = |v: &str| Cargo.proof(doc.as_bytes(), "x", v, "").map(|p| p.digest[0]);
        assert_eq!((digest("1.0.0"), digest("1.1.0"), digest("2.0.0")), (Some(0xaa), Some(0xbb), Some(0xcc)));
        // Named in another line, but not the version of it.
        assert_eq!(digest("1.2.0"), None);
    }

    #[test]
    fn hides_lines() {
        let body = b"{\"name\":\"a\",\"vers\":\"1.0.0\",\"cksum\":\"00ff\",\"pubtime\":\"2024-01-01T00:00:00Z\"}\n{\"name\":\"a\",\"vers\":\"1.1.0\",\"cksum\":\"01\"}\n";
        let l = Cargo.parse(body).unwrap();
        assert_eq!((l.releases[0].published, l.releases[1].published), (Some(1_704_067_200), None));
        assert_eq!(Cargo.hide(body, &[false, true]).unwrap(), body[..body.iter().position(|b| *b == b'\n').unwrap() + 1]);
        assert_eq!(Cargo.proof(body, "a", "1.0.0", "").unwrap().digest, [0, 255]);
    }

    fn pin(package: &str, version: &str) -> Pin {
        Pin { package: package.into(), version: version.into() }
    }

    #[test]
    fn lockfile_pins_only_crates_io() {
        let entry = |name: &str, version: &str, source: &str| {
            format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n{source}dependencies = [\n \"other\",\n]\n\n")
        };
        let from = |s: &str| format!("source = \"{s}\"\n");
        let body = [
            "# generated\nversion = 4\n\n".into(),
            entry("zeta", "2.0.0", &from(CRATES_IO[1])),
            entry("Alpha-One", "1.0.0-rc.1+b", &from(CRATES_IO[0])),
            entry("zeta", "2.0.0", &from(CRATES_IO[0])),
            entry("local", "0.1.0", ""),
            entry("forked", "0.1.0", &from("git+https://example.invalid/forked#abc")),
            entry("private", "0.1.0", &from("registry+https://example.invalid/index")),
            format!("[[patch.unused]]\nname = \"unused\"\nversion = \"1.0.0\"\n{}", from(CRATES_IO[0])),
            entry("last", "3.0.0", &from(CRATES_IO[1])),
        ]
        .concat();
        let expected = [pin("alpha-one", "1.0.0-rc.1+b"), pin("last", "3.0.0"), pin("zeta", "2.0.0")];
        assert_eq!(Cargo.locked("Cargo.lock", body.as_bytes()), expected);
        assert_eq!(Cargo.locked("Cargo.lock", body.replace('\n', "\r\n").as_bytes()), expected);
    }

    #[test]
    fn cached_crates() {
        let c = |p| Cargo.cached(&Cargo.caches()[0], p, b"");
        assert_eq!(c("index.crates.io-0123456789abcdef/Some_Name-1.2.3.crate"), Some(pin("some_name", "1.2.3")));
        assert_eq!(c("github.com-1ecc6299db9ec823/ab-1-0.10.0.crate"), Some(pin("ab-1", "0.10.0")));
        assert_eq!(c("index.crates.io-0123456789abcdef/a-b-1.0.0-rc.1+x-2.crate"), Some(pin("a-b", "1.0.0-rc.1+x-2")));
        for p in [
            "example.invalid-0123456789abcdef/a-1.0.0.crate",
            "github.com-0000000000000000/a-1.0.0.crate",
            "index.crates.io-0/a.crate",
            "index.crates.io-0/-1.0.0.crate",
            "index.crates.io-0/a-1.0.0.tmp",
            "a-1.0.0.crate",
        ] {
            assert_eq!(c(p), None, "{p}");
        }
    }
}

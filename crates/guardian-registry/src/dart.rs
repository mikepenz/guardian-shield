//! Dart and Flutter packages from `pub.dev`, also under its former name `pub.dartlang.org`.
//!
//! One document per package lists every version, when pub.dev got it and the SHA-256 of its archive. Tools choose from
//! it and then fetch the archive. Both dates and checksums are set by pub.dev and are part of its documented interface.

mod pins;
use crate::{
    Algorithm, Cache, Ecosystem, Listing, Open, Pin, Proof, Read, Registry, Release, Request, address,
    json::{self, Entries, Writer},
    text,
};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering};

pub struct Dart;

const HOSTS: [&str; 1] = ["pub.dev"];
const FORMER: &str = "pub.dartlang.org";
/// Real lockfiles are a few hundred KB.
const LARGEST: usize = 8 << 20;
const PINS: usize = 20_000;

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn listing(name: &str) -> Request {
    if is_name(name) { Request::Listing { package: name.into(), checksum: None } } else { Request::Unrecognized }
}

fn archive(name: &str, version: &str, file: &str) -> Request {
    if !is_name(name) || !Dart.is_version(version) {
        return Request::Unrecognized;
    }
    Request::Artifact { package: name.into(), version: version.into(), file: file.into() }
}

#[derive(Deserialize)]
struct Version<'a> {
    #[serde(borrow)]
    version: Cow<'a, str>,
    #[serde(borrow, default)]
    published: Option<Cow<'a, str>>,
    #[serde(default)]
    retracted: bool,
    #[serde(borrow, default)]
    archive_sha256: Option<Cow<'a, str>>,
}

fn versions<'a>(doc: &Entries<'a>) -> Option<Vec<(&'a str, Version<'a>)>> {
    json::items(doc.get("versions")?)?.into_iter().map(|raw| Some((raw, serde_json::from_str(raw).ok()?))).collect()
}

/// The version that pub.dev would name as the newest: no preview and none taken back, as long as another is left.
fn latest<'a>(left: &[&(&'a str, Version<'a>)]) -> Option<&'a str> {
    let rank = |v: &Version| (!v.retracted, !Dart.is_preview(&v.version));
    let best = left.iter().max_by(|a, b| rank(&a.1).cmp(&rank(&b.1)).then_with(|| Dart.compare(&a.1.version, &b.1.version)));
    best.map(|v| v.0)
}

/// A YAML value without its quotes.
fn plain(value: &str) -> &str {
    value.trim().trim_matches(['"', '\''])
}

/// One entry below `packages:` in `pubspec.lock`.
#[derive(Default)]
struct Entry<'a> {
    name: &'a str,
    hosted: bool,
    url: &'a str,
    version: &'a str,
}

impl Entry<'_> {
    fn pin(&self) -> Option<Pin> {
        let host = self.url.strip_prefix("https://")?.trim_end_matches('/');
        let ours = self.hosted && (host == HOSTS[0] || host == FORMER);
        (ours && is_name(self.name) && Dart.is_version(self.version))
            .then(|| Pin { package: self.name.into(), version: self.version.into() })
    }
}

impl Ecosystem for Dart {
    fn id(&self) -> &'static str {
        "pub"
    }
    fn name(&self) -> &'static str {
        "Dart"
    }
    fn osv(&self) -> &'static str {
        "Pub"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &[(FORMER, "pub.dev")]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["pubspec.yaml"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        match parts[..] {
            ["api", "packages", name] => listing(name),
            ["api", "archives", file] => {
                let found = file.strip_suffix(".tar.gz").and_then(|stem| stem.split_once('-'));
                found.map_or(Request::Unrecognized, |(name, version)| archive(name, version, file))
            }
            // The older address, which sends on to the one above.
            ["packages", name, "versions", file] if file.ends_with(".tar.gz") => {
                let version = file.strip_suffix(".tar.gz").unwrap_or_default();
                archive(name, version, &format!("{name}-{file}"))
            }
            _ if path.ends_with(".tar.gz") => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    // What follows `+` counts for pub, so `1.0.0+2` is newer than `1.0.0+1`.
    fn compare(&self, a: &str, b: &str) -> Ordering {
        match (semver::Version::parse(a), semver::Version::parse(b)) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            // Advisories have shorter forms too.
            _ => text::dotted(a, b),
        }
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 128 && semver::Version::parse(version).is_ok()
    }
    fn is_preview(&self, version: &str) -> bool {
        version.split('+').next().is_some_and(|v| v.contains('-'))
    }

    fn page(&self, package: &str, version: &str) -> String {
        address("https://pub.dev/packages", &[package, "versions", version])
    }
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        is_name(package).then(|| (HOSTS[0], format!("/api/packages/{package}")))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let all = versions(&Entries::parse(body)?)?;
        let releases = all.iter().map(|(_, v)| Release {
            version: v.version.clone().into_owned(),
            file: None,
            published: v.published.as_deref().and_then(text::rfc3339),
        });
        Some(Listing { last_change: None, releases: releases.collect() })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let all = versions(&doc)?;
        let left: Vec<_> = all.iter().zip(hidden).filter(|(_, h)| !**h).map(|(v, _)| v).collect();
        let list = format!("[{}]", left.iter().map(|v| v.0).collect::<Vec<_>>().join(","));
        let newest = latest(&left);
        let mut out = Vec::with_capacity(body.len());
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            match key.as_ref() {
                "versions" => w.raw(key, &list),
                "latest" => {
                    if let Some(newest) = newest {
                        w.raw(key, newest);
                    }
                }
                _ => w.raw(key, value),
            }
        }
        w.close();
        Some(out)
    }

    fn proof(&self, listing: &[u8], _package: &str, version: &str, _file: &str) -> Option<Proof> {
        let all = versions(&Entries::parse(listing)?)?;
        let sha256 = all.into_iter().find(|(_, v)| v.version == version)?.1.archive_sha256?;
        let digest = text::hex(&sha256).filter(|d| d.len() == 32)?;
        Some(Proof { algorithm: Algorithm::Sha256, digest, signature: None })
    }

    fn registries(&self) -> &'static [Registry] {
        &[]
    }
    // pub.dev is a website too, which a browser may still open.
    fn closes_only(&self, _host: &str) -> Option<&'static str> {
        Some("/bin/dart")
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["pubspec.lock"]
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(body);
        let mut pins = Vec::new();
        let mut entry = Entry::default();
        let mut inside = false;
        for line in text.lines() {
            let indent = line.len() - line.trim_start().len();
            let Some((key, value)) = line.trim().split_once(':') else { continue };
            if indent <= 2 {
                pins.extend(entry.pin());
                entry = Entry::default();
                if indent == 0 {
                    inside = key == "packages";
                } else if inside {
                    entry.name = plain(key);
                }
            } else if inside {
                match (indent, key) {
                    (4, "source") => entry.hosted = plain(value) == "hosted",
                    (4, "version") => entry.version = plain(value),
                    (6, "url") => entry.url = plain(value),
                    _ => {}
                }
            }
        }
        pins.extend(entry.pin());
        pins.truncate(PINS);
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    fn caches(&self) -> &'static [Cache] {
        &[
            Cache { folder: ".pub-cache/hosted/pub.dev", depth: 1, read: Read::Nothing },
            Cache { folder: ".pub-cache/hosted/pub.dartlang.org", depth: 1, read: Read::Nothing },
        ]
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        let (name, version) = path.strip_suffix("/pubspec.yaml")?.split_once('-')?;
        (is_name(name) && self.is_version(version)).then(|| Pin { package: name.into(), version: version.into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Dart, "pub.dev", path)
    }

    #[test]
    fn knows_every_path_to_an_archive() {
        let file =
            |version: &str| Request::Artifact { package: "path".into(), version: version.into(), file: format!("path-{version}.tar.gz") };
        assert_eq!(what("/api/archives/path-1.9.1.tar.gz"), file("1.9.1"));
        assert_eq!(what("/packages/path/versions/1.9.1.tar.gz"), file("1.9.1"));
        assert_eq!(what("/api/archives/path-1.0.0-dev.1%2B2.tar.gz"), file("1.0.0-dev.1+2"));
        assert_eq!(what("/api/packages/path"), Request::Listing { package: "path".into(), checksum: None });
        for pass in ["/api/packages/path/versions/1.9.1", "/api/packages/path/advisories", "/packages/path"] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in ["//api/archives/path-1.9.1.tar.gz", "/api/archives/path.tar.gz", "/api/archives/path-1.9.tar.gz", "/x.tar.gz"] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
        assert_eq!(crate::for_host("pub.dartlang.org").unwrap().1, "pub.dev");
    }

    #[test]
    fn versions_are_ordered_as_pub_orders_them() {
        let ordered = ["1.0.0-dev.1", "1.0.0", "1.0.0+1", "1.0.0+2", "1.0.1", "1.10.0"];
        for pair in ordered.windows(2) {
            assert_eq!(Dart.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
        assert_eq!(Dart.compare("v1.2", "1.2.0"), Ordering::Equal);
    }

    #[test]
    fn hides_versions_and_names_another_as_latest() {
        let sha = "a".repeat(64);
        let v = |version: &str, more: &str| {
            format!(r#"{{"version":"{version}","published":"2024-10-17T08:37:58.135322Z","archive_sha256":"{sha}"{more}}}"#)
        };
        let (a, b, c, d) = (v("1.0.0", ""), v("2.0.0", r#","retracted":true"#), v("3.0.0-pre", ""), v("4.0.0", ""));
        let body = format!(r#"{{"name":"a","latest":{d},"versions":[{a},{b},{c},{d}]}}"#);
        let listing = Dart.parse(body.as_bytes()).unwrap();
        assert_eq!(listing.releases[0].published, Some(1_729_154_278));
        assert_eq!(listing.releases.len(), 4);
        let out = String::from_utf8(Dart.hide(body.as_bytes(), &[false, false, false, true]).unwrap()).unwrap();
        assert_eq!(out, format!(r#"{{"name":"a","latest":{a},"versions":[{a},{b},{c}]}}"#));
        let out = String::from_utf8(Dart.hide(body.as_bytes(), &[true; 4]).unwrap()).unwrap();
        assert_eq!(out, r#"{"name":"a","versions":[]}"#);
        let proof = Dart.proof(body.as_bytes(), "a", "2.0.0", "a-2.0.0.tar.gz").unwrap();
        assert_eq!(proof.digest, vec![0xaa; 32]);
        assert_eq!(Dart.proof(body.as_bytes(), "a", "9.0.0", "a-9.0.0.tar.gz"), None);
    }

    #[test]
    fn reads_the_lockfile_and_the_cache() {
        let lock = br#"# Generated by pub
packages:
  async:
    dependency: transitive
    description:
      name: async
      sha256: "947bfcf187f74dbc5e146c9eb9c0f10c9f8b30743e341481c1e2ed3ecc18c20c"
      url: "https://pub.dev"
    source: hosted
    version: "2.11.0"
  old:
    dependency: "direct main"
    description:
      name: old
      url: "https://pub.dartlang.org"
    source: hosted
    version: "1.0.0+1"
  private:
    dependency: "direct main"
    description:
      name: private
      url: "https://pub.acme.test"
    source: hosted
    version: "1.0.0"
  flutter:
    dependency: "direct main"
    description: flutter
    source: sdk
    version: "0.0.0"
sdks:
  dart: ">=3.0.0 <4.0.0"
"#;
        let found: Vec<_> = Dart.locked("pubspec.lock", lock).into_iter().map(|p| (p.package, p.version)).collect();
        assert_eq!(found, [("async".into(), "2.11.0".into()), ("old".into(), "1.0.0+1".into())] as [(String, String); 2]);
        let cache = &Dart.caches()[0];
        assert_eq!(Dart.cached(cache, "async-2.11.0/pubspec.yaml", b""), Some(Pin { package: "async".into(), version: "2.11.0".into() }));
        assert_eq!(Dart.cached(cache, "async-2.11.0/README.md", b""), None);
    }
}

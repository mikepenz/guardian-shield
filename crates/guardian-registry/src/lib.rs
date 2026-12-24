//! Package ecosystems. Each one lives in its own module and owns everything specific to it.
//! The daemon, policy and UI only use [`Ecosystem`], so they never match on a concrete one.
//!
//! Modules are pure: bytes in, bytes out. No network, no clock, no policy.
//!
//! To add an ecosystem: write its module, then add it to [`ALL`]. The tests below check the rest.

mod cargo;
mod json;
mod maven;
mod npm;
mod pypi;
mod text;

use std::{borrow::Cow, cmp::Ordering};

/// What the rest of the app needs to know about an ecosystem.
pub trait Ecosystem: Sync {
    /// Stable key for the database and API. Never change it after release.
    fn id(&self) -> &'static str;
    /// Name shown to people.
    fn name(&self) -> &'static str;
    /// Ecosystem name in OSV data.
    fn osv(&self) -> &'static str;
    /// Public hosts that serve metadata or packages.
    fn hosts(&self) -> &'static [&'static str];
    /// Files that mark a project root.
    fn manifests(&self) -> &'static [&'static str];

    /// What a GET asks for. `path` is decoded and has no query. Use [`classify`], which also rejects odd paths.
    fn classify(&self, host: &str, path: &str) -> Request;
    /// One spelling per package, so lookups in the database and in advisories match.
    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering;

    /// Versions that people get only when they ask for them.
    fn is_preview(&self, version: &str) -> bool {
        version.contains('-')
    }
    /// What to trust when someone trusts whoever published a package: a pattern such as `@scope/*`, or only the package.
    fn publisher(&self, package: &str) -> String {
        package.to_owned()
    }

    /// The page about a version for people, on the website of the registry.
    fn page(&self, package: &str, version: &str) -> String;

    /// Where the listing of a package is, for an artifact that was requested from `host`.
    /// `None` when artifacts are dated by [`Dates::Probe`] and need no listing.
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)>;
    /// The `Accept` header to send for a listing, given what the client accepts.
    fn listing_accept(&self, _client: &str) -> &'static str {
        "*/*"
    }
    /// How to date releases when the listing itself has no dates.
    fn dates(&self) -> Dates {
        Dates::Listed
    }
    /// Path of a small file that is published together with a version. Only for [`Dates::Probe`].
    fn probe_path(&self, _listing_path: &str, _package: &str, _version: &str) -> Option<String> {
        None
    }

    fn parse(&self, body: &[u8]) -> Option<Listing>;
    /// The listing without the hidden releases. `hidden` has one entry per release, in the order of [`Self::parse`].
    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>>;
    /// Converts a listing for clients that cannot read the form we fetch. Returns the content type with it.
    fn present(&self, _body: &[u8], _client_accept: &str) -> Option<(Vec<u8>, &'static str)> {
        None
    }

    /// Registries that a mirror can stand in for.
    fn registries(&self) -> &'static [Registry];
    /// Path below the address of a mirror, for a raw path of the public registry. `None` stays with the public one.
    fn mirror_path(&self, _host: &str, _path: &str) -> Option<String> {
        None
    }
    /// For registries that keep files on another host: the document of a mirror that tells where a file is.
    fn mirror_index(&self, _package: &str) -> Option<String> {
        None
    }
    /// Address of a file according to that document. Can be relative to it.
    fn mirror_file(&self, _index: &[u8], _version: &str, _file: &str) -> Option<String> {
        None
    }
    /// Answers that are always the same, so a mirror does not need them.
    fn constant(&self, _host: &str, _path: &str) -> Option<&'static str> {
        None
    }
    /// A listing from a mirror with links to the public registry, so lockfiles do not depend on the mirror.
    fn localize<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        Some(Cow::Borrowed(body))
    }

    /// Whether a file is the package itself. Descriptions are read for many versions that are never used.
    fn is_package(&self, _file: &str) -> bool {
        true
    }
    /// What the listing promises about one file.
    fn proof(&self, _listing: &[u8], _version: &str, _file: &str) -> Option<Proof> {
        None
    }
    /// Names of the files that pin exact versions for a project.
    fn lockfiles(&self) -> &'static [&'static str] {
        &[]
    }
    /// The versions a lockfile pins from the public registry. Skips what comes from elsewhere: folders, Git, other servers.
    fn locked(&self, _file: &str, _body: &[u8]) -> Vec<Pin> {
        Vec::new()
    }
    /// Where the tools of this ecosystem keep what they downloaded.
    fn caches(&self) -> &'static [Cache] {
        &[]
    }
    /// The version a file of a cache belongs to. `path` is relative to the folder of the cache, with `/` between its parts.
    /// `body` is empty unless [`Cache::read`] asks for it.
    fn cached(&self, _cache: &Cache, _path: &str, _body: &[u8]) -> Option<Pin> {
        None
    }

    /// Keys the registry signs with. Empty when it does not sign.
    fn signing_keys(&self) -> &'static [SigningKey] {
        &[]
    }
}

/// One exact version that is on this Mac already. The name is normalized.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pin {
    pub package: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cache {
    /// Relative to the home folder.
    pub folder: &'static str,
    /// How many folders below it files can be.
    pub depth: usize,
    pub read: Read,
}

/// Which files of a cache tell something by their content. All others are known by their path.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Nothing,
    Named(&'static str),
    All,
}

/// Joins parts of an address. Names come from outside, so everything unusual in them is escaped.
fn address(base: &str, parts: &[&str]) -> String {
    let mut out = base.to_owned();
    for part in parts.iter().filter(|p| !p.is_empty()) {
        out.push('/');
        for b in part.bytes() {
            // An npm scope keeps its slash.
            if b.is_ascii_alphanumeric() || b"-_.~@+/".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
        }
    }
    out
}

/// A registry as people know it. The first host is its key and never changes.
#[derive(Debug)]
pub struct Registry {
    pub name: &'static str,
    pub hosts: &'static [&'static str],
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Request {
    /// The versions of a package. With `checksum`, the client wants only a digest of that document.
    Listing { package: String, checksum: Option<Algorithm> },
    /// A file of one version.
    Artifact { package: String, version: String, file: String },
    /// Search, login, publish and so on. Passed on unchanged.
    Other,
    /// Looks like a package but cannot be identified. Blocked, or a crafted lockfile could avoid the checks.
    Unrecognized,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Dates {
    /// The listing has them.
    Listed,
    /// A larger form of the listing has them, fetched with this `Accept` header.
    Larger(&'static str),
    /// Only the `Last-Modified` of a file per version tells.
    Probe,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Nothing was published after this moment. Unix seconds.
    pub last_change: Option<i64>,
    pub releases: Vec<Release>,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Release {
    pub version: String,
    /// Set where files of one version are published separately and so have their own date.
    pub file: Option<String>,
    pub published: Option<i64>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Algorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Proof {
    pub algorithm: Algorithm,
    pub digest: Vec<u8>,
    pub signature: Option<Signature>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Signature {
    pub key_id: String,
    pub message: String,
    pub value: Vec<u8>,
}

/// An ECDSA P-256 key.
pub struct SigningKey {
    pub id: &'static str,
    /// Uncompressed point, base64 of the SubjectPublicKeyInfo.
    pub spki: &'static str,
    /// Releases published later must not use this key.
    pub expires: Option<i64>,
}

/// Every supported ecosystem. This is the only list.
pub static ALL: &[&dyn Ecosystem] = &[&maven::Maven, &npm::Npm, &cargo::Cargo, &pypi::PyPi];

pub fn for_host(host: &str) -> Option<&'static dyn Ecosystem> {
    ALL.iter().copied().find(|e| e.hosts().iter().any(|h| h.eq_ignore_ascii_case(host)))
}

pub fn by_id(id: &str) -> Option<&'static dyn Ecosystem> {
    ALL.iter().copied().find(|e| e.id() == id)
}

pub fn is_manifest(file: &str) -> bool {
    ALL.iter().any(|e| e.manifests().contains(&file))
}

/// Identifies a request by its raw path. Servers may read odd paths differently than we do, so those are refused.
pub fn classify(ecosystem: &dyn Ecosystem, host: &str, raw_path: &str) -> Request {
    let path = raw_path.split(['?', '#']).next().unwrap_or_default();
    match text::percent_decode(path) {
        Some(p) if p.starts_with('/') && !p.contains(['%', '\\', '\0']) && !p[1..].split('/').any(|s| matches!(s, "." | "..")) && !p.contains("//") => {
            ecosystem.classify(host, &p)
        }
        _ => Request::Unrecognized,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_package_has_a_page_and_odd_names_cannot_change_it() {
        let page = |id: &str, p: &str, v: &str| by_id(id).unwrap().page(p, v);
        assert_eq!(page("npm", "@a/b", "1.0.0"), "https://www.npmjs.com/package/@a/b/v/1.0.0");
        assert_eq!(page("npm", "a", ""), "https://www.npmjs.com/package/a");
        assert_eq!(page("cargo", "serde", "1.0.0"), "https://crates.io/crates/serde/1.0.0");
        assert_eq!(page("pypi", "a", "1!2"), "https://pypi.org/project/a/1%212");
        assert_eq!(page("maven", "org.x:y", "1"), "https://central.sonatype.com/artifact/org.x/y/1");
        assert_eq!(page("maven", "androidx.core:core", "1.9"), "https://maven.google.com/web/index.html#androidx.core%3Acore%3A1.9");
        assert_eq!(page("maven", "com.x:com.x.gradle.plugin", "1"), "https://plugins.gradle.org/plugin/com.x/1");
        for e in ALL {
            assert!(page(e.id(), "a?b#c\"<", "1").starts_with("https://"));
            assert!(!page(e.id(), "a?b\"<", "1").contains(['?', '"', '<']));
        }
    }

    #[test]
    fn every_ecosystem_is_complete_and_distinct() {
        let (mut ids, mut hosts) = (HashSet::new(), HashSet::new());
        for e in ALL {
            assert!(ids.insert(e.id()), "duplicate id {}", e.id());
            assert!(!e.name().is_empty() && !e.osv().is_empty() && !e.manifests().is_empty(), "{} is incomplete", e.id());
            assert!(!e.hosts().is_empty(), "{} has no hosts", e.id());
            for h in e.hosts() {
                assert_eq!(*h, h.to_ascii_lowercase());
                assert!(hosts.insert(*h), "{h} belongs to two ecosystems");
            }
            assert!(!e.registries().is_empty(), "{} has no mirrors", e.id());
            assert!(e.registries().iter().flat_map(|r| r.hosts).all(|h| e.hosts().contains(h)));
        }
    }

    #[test]
    fn every_ecosystem_survives_foreign_input_and_orders_versions() {
        for e in ALL {
            for body in [&b""[..], b"{", b"[]", b"null", b"<a>", b"\xff\xfe", b"{\"versions\":3}", b"<versions><version>"] {
                if let Some(l) = e.parse(body) {
                    let _ = e.hide(body, &vec![true; l.releases.len()]);
                }
                let _ = e.localize(body);
                let _ = e.mirror_file(body, "1.0.0", "x-1.0.0.crate");
                let _ = e.proof(body, "1.0.0", "x");
                let _ = e.present(body, "text/html");
                for file in e.lockfiles() {
                    let _ = e.locked(file, body);
                }
                for cache in e.caches() {
                    let _ = e.cached(cache, "a/b/c", body);
                }
            }
            assert_eq!(e.compare("1.10.0", "1.9.0"), Ordering::Greater, "{}", e.id());
            assert_eq!(e.compare("1.0.0", "1.0.0"), Ordering::Equal, "{}", e.id());
            assert!(!e.is_preview("1.0.0") && e.is_preview(if e.id() == "pypi" { "1.0.0rc1" } else { "1.0.0-rc.1" }), "{}", e.id());
            for host in e.hosts() {
                assert_eq!(classify(*e, host, "/a/../b"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "//a/-/a-1.0.0.tgz"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "/a/%2e%2e/b"), Request::Unrecognized);
                assert_eq!(classify(*e, host, "/a%252fb"), Request::Unrecognized);
            }
        }
    }

    #[test]
    fn finds_ecosystem_by_exact_host() {
        assert_eq!(for_host("Registry.npmjs.org").unwrap().id(), "npm");
        assert_eq!(for_host("dl.google.com").unwrap().id(), "maven");
        assert!(for_host("evil-registry.npmjs.org").is_none());
        assert!(for_host("example.com").is_none());
    }
}

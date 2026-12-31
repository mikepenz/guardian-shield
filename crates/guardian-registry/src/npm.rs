//! npm registry, used by npm, pnpm, Yarn and Bun.

mod import;
mod repositories;

mod pins;
use crate::{
    Address, Algorithm, Cache, Dates, Ecosystem, Listing, Open, Pin, Proof, Registry, Release, Request, Signature, SigningKey,
    json::{self, Entries, Writer},
    text,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{borrow::Cow, cmp::Ordering, collections::HashSet};

pub struct Npm;

/// The short form installs ask for. It has no publish dates, only the date of the last change.
const SHORT: &str = "application/vnd.npm.install-v1+json";
const FULL: &str = "application/json";

impl Ecosystem for Npm {
    fn id(&self) -> &'static str {
        "npm"
    }
    fn name(&self) -> &'static str {
        "npm"
    }
    fn shown_at_first(&self) -> bool {
        true
    }
    fn osv(&self) -> &'static str {
        "npm"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["registry.npmjs.org"]
    }
    // Yarn asks for the first by default.
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &[("registry.yarnpkg.com", "registry.npmjs.org"), ("registry.npmjs.com", "registry.npmjs.org")]
    }
    fn page(&self, package: &str, version: &str) -> String {
        crate::address("https://www.npmjs.com/package", &if version.is_empty() { vec![package] } else { vec![package, "v", version] })
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["package.json"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::semver(a, b)
    }
    fn publisher(&self, package: &str) -> String {
        package.split_once('/').map_or_else(|| package.into(), |(scope, _)| format!("{scope}/*"))
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let path = &path[1..];
        if path.starts_with("-/") || path.is_empty() {
            return Request::Other;
        }
        // `@scope/name` counts as one part.
        let name_end = if path.starts_with('@') { path.match_indices('/').nth(1) } else { path.match_indices('/').next() }.map(|(i, _)| i);
        let (package, rest) = name_end.map_or((path, ""), |i| (&path[..i], &path[i + 1..]));
        if let Some(file) = rest.strip_prefix("-/") {
            let short = package.rsplit('/').next().unwrap_or(package);
            let version = file.strip_prefix(short).and_then(|f| f.strip_prefix('-')).and_then(|f| f.strip_suffix(".tgz"));
            return match version {
                Some(v) if !v.is_empty() && !v.contains('/') => {
                    Request::Artifact { package: package.into(), version: v.into(), file: file.into() }
                }
                _ => Request::Unrecognized,
            };
        }
        if rest.is_empty() && !path.ends_with('/') && (!package.starts_with('@') || package.contains('/')) {
            Request::Listing { package: package.into(), checksum: None }
        // The registry answers `name/` with the listing as well, which would pass with every version.
        } else if path.ends_with(".tgz") || (rest.is_empty() && path.ends_with('/')) {
            Request::Unrecognized
        } else {
            Request::Other
        }
    }

    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        Some(("registry.npmjs.org", format!("/{}", package.replace('/', "%2f"))))
    }
    fn listing_accept(&self, client: &str) -> &'static str {
        if client.contains(SHORT) { SHORT } else { FULL }
    }
    fn dates(&self) -> Dates {
        Dates::Larger(FULL)
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        import::LOCKFILES
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        import::locked(file, body)
    }
    fn caches(&self) -> &'static [Cache] {
        import::CACHES
    }
    fn cached(&self, _cache: &Cache, _path: &str, body: &[u8]) -> Option<Pin> {
        import::cached(body)
    }
    fn is_settings(&self, file: &str) -> bool {
        repositories::SETTINGS.contains(&file)
    }
    fn home_settings(&self) -> &'static [&'static str] {
        repositories::HOME
    }
    fn repositories(&self, file: &str, body: &[u8]) -> Vec<Address> {
        repositories::repositories(file, body)
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let doc = Entries::parse(body)?;
        let time = doc.get("time").and_then(Entries::of);
        let mut dates: Vec<(&str, i64)> = Vec::new();
        if let Some(t) = &time {
            dates = t.0.iter().filter_map(|(k, v)| Some((k.as_ref(), text::rfc3339(v.trim_matches('"'))?))).collect();
            dates.sort_unstable_by(|a, b| a.0.cmp(b.0));
        }
        let date = |v: &str| dates.binary_search_by(|d| d.0.cmp(v)).ok().map(|i| dates[i].1);
        let last_change = doc.get("modified").and_then(|m| text::rfc3339(m.trim_matches('"'))).or_else(|| date("modified"));
        let versions = Entries::of(doc.get("versions")?)?;
        let releases = versions.0.iter().map(|(v, _)| Release { version: v.to_string(), file: None, published: date(v) }).collect();
        Some(Listing { last_change, releases })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let versions = Entries::of(doc.get("versions")?)?;
        let gone: HashSet<&str> = versions.0.iter().zip(hidden).filter(|(_, h)| **h).map(|((v, _), _)| v.as_ref()).collect();
        let mut out = Vec::with_capacity(body.len());
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            match key.as_ref() {
                "versions" | "time" => {
                    let entries = Entries::of(value)?;
                    let mut inner = Writer::open(w.key(key));
                    for (v, raw) in entries.0.iter().filter(|(v, _)| !gone.contains(v.as_ref())) {
                        inner.raw(v, raw);
                    }
                    inner.close();
                }
                "dist-tags" => {
                    let tags = Entries::of(value)?;
                    let mut inner = Writer::open(w.key(key));
                    for (tag, raw) in &tags.0 {
                        let target = json::string(raw)?;
                        if !gone.contains(target.as_str()) {
                            inner.raw(tag, raw);
                        } else if tag == "latest"
                            && let Some(v) = previous(&versions, &gone, &target)
                        {
                            serde_json::to_writer(inner.key(tag), v).ok()?;
                        }
                    }
                    inner.close();
                }
                _ => w.raw(key, value),
            }
        }
        w.close();
        Some(out)
    }

    fn registries(&self) -> &'static [Registry] {
        &[Registry { name: "npm", hosts: &["registry.npmjs.org"] }]
    }

    // At the root, since npm replaces the public address in a lockfile with the whole address of its registry, and some of
    // its parts drop a path. Listings keep the public links, which is also what lockfiles get.
    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[("", "registry.npmjs.org")]
    }
    // What `npm audit` sends.
    fn only_asks(&self, path: &str) -> bool {
        matches!(path, "/-/npm/v1/security/advisories/bulk" | "/-/npm/v1/security/audits/quick")
    }

    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        matches!(crate::classify(self, host, path), Request::Listing { .. } | Request::Artifact { .. }).then(|| path[1..].to_owned())
    }

    fn localize<'a>(&self, body: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        let doc = Entries::parse(body)?;
        let name = json::string(doc.get("name")?)?;
        let short = name.rsplit('/').next()?;
        let mut out = Vec::with_capacity(body.len() + 1024);
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            if key != "versions" {
                w.raw(key, value);
                continue;
            }
            let mut versions = Writer::open(w.key(key));
            for (version, manifest) in &Entries::of(value)?.0 {
                let mut fields = Writer::open(versions.key(version));
                for (key, value) in &Entries::of(manifest)?.0 {
                    if key != "dist" {
                        fields.raw(key, value);
                        continue;
                    }
                    let mut dist = Writer::open(fields.key(key));
                    for (key, value) in &Entries::of(value)?.0 {
                        if key == "tarball" {
                            serde_json::to_writer(dist.key(key), &format!("https://registry.npmjs.org/{name}/-/{short}-{version}.tgz"))
                                .ok()?;
                        } else {
                            dist.raw(key, value);
                        }
                    }
                    dist.close();
                }
                fields.close();
            }
            versions.close();
        }
        w.close();
        Some(out.into())
    }

    fn proof(&self, listing: &[u8], package: &str, version: &str, _file: &str) -> Option<Proof> {
        #[derive(serde::Deserialize)]
        struct Manifest {
            dist: Dist,
        }
        #[derive(serde::Deserialize)]
        struct Dist {
            integrity: Option<String>,
            shasum: Option<String>,
            #[serde(default)]
            signatures: Vec<Sig>,
        }
        #[derive(serde::Deserialize)]
        struct Sig {
            keyid: String,
            sig: String,
        }

        let doc = Entries::parse(listing)?;
        let manifest: Manifest = serde_json::from_str(Entries::of(doc.get("versions")?)?.get(version)?).ok()?;
        let dist = manifest.dist;
        // Old packages have only a SHA-1.
        let Some(integrity) = dist.integrity else {
            return Some(Proof { algorithm: Algorithm::Sha1, digest: text::hex(&dist.shasum?)?, signature: None });
        };
        let digest = STANDARD.decode(integrity.split(' ').find_map(|i| i.strip_prefix("sha512-"))?).ok()?;
        let key = |s: &Sig| self.signing_keys().iter().any(|k| k.id == s.keyid);
        let sig = dist.signatures.iter().position(key).unwrap_or(0);
        let signature = dist.signatures.into_iter().nth(sig).and_then(|s| {
            // The name that was asked for. With the one in the listing, a package could be passed off as another.
            Some(Signature { message: format!("{package}@{version}:{integrity}"), value: STANDARD.decode(s.sig).ok()?, key_id: s.keyid })
        });
        Some(Proof { algorithm: Algorithm::Sha512, digest, signature })
    }

    /// From https://registry.npmjs.org/-/npm/v1/keys, read on 2026-12-24.
    fn signed_by(&self) -> Option<&'static str> {
        Some("The public registry signs every version. Copies from elsewhere often lack it.")
    }
    fn signing_keys(&self) -> &'static [SigningKey] {
        &[
            SigningKey {
                id: "SHA256:DhQ8wR5APBvFHLF/+Tc+AYvPOdTpcIDqOhxsBHRwC7U",
                spki: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEY6Ya7W++7aUPzvMTrezH6Ycx3c+HOKYCcNGybJZSCJq/fd7Qa8uuAKtdIkUQtQiEKERhAmE5lMMJhP8OkDOa2g==",
                expires: None,
            },
            SigningKey {
                id: "SHA256:jl3bwswu80PjjokCgh0o2w5c2U4LhQAE57gj9cz1kzA",
                spki: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1Olb3zMAFFxXKHiIkQO5cJ3Yhl5i6UPp+IhuteBJbuHcA5UogKo0EWtlWwW6KSaKoTNEYL7JlCQiVnkhBktUgg==",
                expires: Some(1_738_108_800),
            },
        ]
    }
}

/// The newest visible release below a hidden one. Never goes up, since a higher version may be there on purpose under
/// another tag.
fn previous<'a>(versions: &'a Entries, gone: &HashSet<&str>, hidden: &str) -> Option<&'a str> {
    let below = || versions.0.iter().map(|(v, _)| v.as_ref()).filter(|v| !gone.contains(v) && text::semver(v, hidden).is_lt());
    below().filter(|v| !v.contains('-')).max_by(|a, b| text::semver(a, b)).or_else(|| below().max_by(|a, b| text::semver(a, b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &[u8] = br#"{"name":"a","dist-tags":{"latest":"1.2.0","next":"2.0.0-rc.1","old":"1.0.0"},"versions":{"1.0.0":{"x":1},"1.1.0":{"x":2},"1.2.0":{"x":3},"2.0.0-rc.1":{}},"time":{"modified":"2026-12-20T00:00:00.000Z","1.0.0":"2024-01-01T00:00:00.000Z","1.1.0":"2024-02-01T00:00:00.000Z","1.2.0":"2026-12-20T00:00:00.000Z"},"readme":"\u00e9 {\"versions\":1}"}"#;

    fn artifact(package: &str, version: &str, file: &str) -> Request {
        Request::Artifact { package: package.into(), version: version.into(), file: file.into() }
    }

    #[test]
    fn a_signature_counts_only_for_the_package_that_was_asked_for() {
        let doc = br#"{"name":"b","versions":{"1.0.0":{"name":"b","dist":{"integrity":"sha512-AAAA","signatures":[{"keyid":"k","sig":"AAAA"}]}}}}"#;
        assert_eq!(Npm.proof(doc, "a", "1.0.0", "").unwrap().signature.unwrap().message, "a@1.0.0:sha512-AAAA");
    }

    #[test]
    fn requests() {
        let c = |p| crate::classify(&Npm, "registry.npmjs.org", p);
        assert_eq!(c("/is-odd"), Request::Listing { package: "is-odd".into(), checksum: None });
        assert_eq!(c("/@babel%2fcore?write=true"), Request::Listing { package: "@babel/core".into(), checksum: None });
        assert_eq!(c("/@babel/core/-/core-7.24.0.tgz"), artifact("@babel/core", "7.24.0", "core-7.24.0.tgz"));
        assert_eq!(c("/a-1/-/a-1-2.0.0-rc.1.tgz"), artifact("a-1", "2.0.0-rc.1", "a-1-2.0.0-rc.1.tgz"));
        assert_eq!(c("/-/npm/v1/keys"), Request::Other);
        assert_eq!(c("/is-odd/latest"), Request::Other);
        assert_eq!(c("/a/-/b-1.0.0.tgz"), Request::Unrecognized);
        assert_eq!(c("/a/b/c-1.0.0.tgz"), Request::Unrecognized);
        for listing_in_disguise in ["/is-odd/", "/@babel/core/", "/@babel%2fcore/", "/@babel/"] {
            assert_eq!(c(listing_in_disguise), Request::Unrecognized, "{listing_in_disguise}");
        }
    }

    #[test]
    fn hides_versions_and_moves_latest_back() {
        let l = Npm.parse(DOC).unwrap();
        assert_eq!(l.releases.len(), 4);
        assert_eq!(l.releases[0].published, Some(1_704_067_200));
        assert_eq!(l.last_change, l.releases[2].published);
        let out = Npm.hide(DOC, &[false, false, true, true]).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(v["dist-tags"], serde_json::json!({"latest": "1.1.0", "old": "1.0.0"}));
        assert_eq!(v["versions"], serde_json::json!({"1.0.0": {"x": 1}, "1.1.0": {"x": 2}}));
        assert!(v["time"].get("1.2.0").is_none() && v["time"].get("modified").is_some());
        assert_eq!(v["readme"], "é {\"versions\":1}");
        // Hiding nothing keeps every byte.
        assert_eq!(Npm.hide(DOC, &[false; 4]).unwrap(), DOC);
    }
}

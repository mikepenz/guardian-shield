//! NuGet. `api.nuget.org` has the listings and the packages, the older feed sends tools to `globalcdn.nuget.org`.
//!
//! The versions of a package are listed twice: by name in `v3-flatcontainer`, and with their details in the
//! registration, which can be split into pages. A package is a `.nupkg` file, and the same one is served under several
//! paths.
//!
//! The registration says when a version was published. A download is dated by the `Last-Modified` of the file, which is
//! a few minutes later, and which is later still where nuget.org wrote a file again, as it did when it signed everything
//! in 2018. Nobody promises that header.

mod pins;
use crate::{
    Cache, Dates, Ecosystem, Listing, Open, Pin, Read, Registry, Release, Request, address,
    json::{self, Entries, Writer},
    text::{self, Dotted},
};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering, collections::BTreeMap};

pub struct NuGet;

const API: &str = "api.nuget.org";
/// Real files are a few hundred KB.
const LARGEST: usize = 8 << 20;
const PINS: usize = 20_000;

fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && !text.starts_with('.')
        && !text.contains("..")
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// The form in paths: without what follows `+`, and in small letters.
fn spelled(version: &str) -> String {
    version.split('+').next().unwrap_or_default().to_ascii_lowercase()
}

/// A version as nuget.org writes it in a path or a file name.
fn is_exact(version: &str) -> bool {
    version.len() <= 128
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
        && Dotted::parse(version).is_some_and(|v| (3..=4).contains(&v.numbers.len()))
}

fn lower(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|b| b.is_ascii_uppercase()) { text.to_ascii_lowercase().into() } else { text.into() }
}

fn file_path(package: &str, version: &str) -> String {
    format!("/v3-flatcontainer/{package}/{version}/{package}.{version}.nupkg")
}

fn listing_of(id: &str) -> Request {
    if is_id(id) { Request::Listing { package: id.to_ascii_lowercase(), checksum: None } } else { Request::Unrecognized }
}

fn package(id: &str, version: &str, file: &str) -> Request {
    if !is_id(id) || !is_exact(version) {
        return Request::Unrecognized;
    }
    Request::Artifact { package: id.to_ascii_lowercase(), version: version.to_ascii_lowercase(), file: file.to_ascii_lowercase() }
}

/// `name.1.2.3.nupkg` has no mark between name and version. The version starts at the first part that is a number and can
/// start one, since names with such a part are very rare.
fn split(file: &str) -> Request {
    let Some(stem) = file.strip_suffix(".nupkg") else { return Request::Unrecognized };
    let found = stem.match_indices('.').map(|(i, _)| (&stem[..i], &stem[i + 1..])).find(|(_, version)| is_exact(version));
    found.map_or(Request::Unrecognized, |(id, version)| package(id, version, file))
}

/// The pages of one of the registrations, or their items.
fn leaves<'a>(items: &'a str, out: &mut Vec<&'a str>) -> Option<()> {
    for item in json::items(items)? {
        let entry = Entries::of(item)?;
        match entry.get("items") {
            Some(inner) => out.extend(json::items(inner)?),
            None if entry.get("catalogEntry").is_some() => out.push(item),
            // A page that is fetched on its own.
            None => {}
        }
    }
    Some(())
}

fn release(version: &str, published: Option<i64>) -> Release {
    Release { version: spelled(version), file: None, published }
}

fn detailed(leaf: &str) -> Option<Release> {
    let entry = Entries::of(Entries::of(leaf)?.get("catalogEntry")?)?;
    let version = json::string(entry.get("version")?)?;
    // A version that was taken off the list is said to be from 1900.
    let published = entry.get("published").and_then(|p| text::utc(p.trim_matches('"'))).filter(|t| *t > 0);
    Some(release(&version, published))
}

/// Writes the items without the hidden ones. `hidden` is walked in the order of [`leaves`].
fn kept(items: &str, hidden: &mut std::slice::Iter<bool>, out: &mut Vec<u8>) -> Option<usize> {
    let mut count = 0;
    let mut next = |out: &mut Vec<u8>, text: &str| {
        if count > 0 {
            out.push(b',');
        }
        out.extend_from_slice(text.as_bytes());
        count += 1;
    };
    out.push(b'[');
    for item in json::items(items)? {
        let entry = Entries::of(item)?;
        if let Some(inner) = entry.get("items") {
            let mut page = Vec::with_capacity(item.len());
            let mut leaves = Vec::new();
            for leaf in json::items(inner)? {
                if !*hidden.next()? {
                    leaves.push(leaf);
                }
            }
            let mut w = Writer::open(&mut page);
            for (key, value) in &entry.0 {
                match key.as_ref() {
                    "items" => w.key(key).extend_from_slice(format!("[{}]", leaves.join(",")).as_bytes()),
                    "count" => w.raw(key, &leaves.len().to_string()),
                    _ => w.raw(key, value),
                }
            }
            w.close();
            next(out, std::str::from_utf8(&page).ok()?);
        } else if entry.get("catalogEntry").is_none() || !*hidden.next()? {
            next(out, item);
        }
    }
    out.push(b']');
    Some(count)
}

#[derive(Deserialize)]
struct Lock {
    dependencies: BTreeMap<String, BTreeMap<String, Locked>>,
}

#[derive(Deserialize)]
struct Locked {
    #[serde(rename = "type", default)]
    kind: String,
    resolved: Option<String>,
}

/// The value of `name="…"` in one element.
fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    element.match_indices(name).find_map(|(i, _)| {
        // Not the end of a longer name.
        element[..i].ends_with(char::is_whitespace).then_some(())?;
        let rest = element[i + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split_once(quote).map(|(value, _)| value)
    })
}

fn pins(found: impl Iterator<Item = (String, String)>) -> Vec<Pin> {
    let valid = found.filter(|(id, version)| is_id(id) && NuGet.is_version(version));
    let mut pins: Vec<_> = valid.take(PINS).map(|(id, v)| Pin { package: id.to_ascii_lowercase(), version: spelled(&v) }).collect();
    pins.sort_unstable();
    pins.dedup();
    pins
}

impl Ecosystem for NuGet {
    fn id(&self) -> &'static str {
        "nuget"
    }
    fn name(&self) -> &'static str {
        "NuGet"
    }
    fn osv(&self) -> &'static str {
        "NuGet"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[API, "globalcdn.nuget.org"]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["packages.lock.json", "packages.config", "Directory.Packages.props", "global.json", "nuget.config"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        let registration = |hive: &str| hive.starts_with("registration");
        match parts[..] {
            ["v3-flatcontainer", id, "index.json"] => listing_of(id),
            ["v3", hive, id, "index.json"] | ["v3", hive, id, "page", _, _] if registration(hive) => listing_of(id),
            ["v3-flatcontainer", id, version, file] if file.ends_with(".nupkg") => {
                if file.eq_ignore_ascii_case(&format!("{id}.{version}.nupkg")) { package(id, version, file) } else { Request::Unrecognized }
            }
            ["packages", file] if file.ends_with(".nupkg") => split(file),
            _ => {
                let last = path.trim_end_matches('/').to_ascii_lowercase();
                if last.ends_with(".nupkg") || last.ends_with(".snupkg") { Request::Unrecognized } else { Request::Other }
            }
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_ascii_lowercase()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::dotted(&lower(a), &lower(b))
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 128 && Dotted::parse(version).is_some_and(|v| (2..=4).contains(&v.numbers.len()))
    }
    fn is_preview(&self, version: &str) -> bool {
        version.split('+').next().is_some_and(|v| v.contains('-'))
    }

    fn page(&self, package: &str, version: &str) -> String {
        address("https://www.nuget.org/packages", &[package, version])
    }
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        is_id(package).then(|| (API, format!("/v3-flatcontainer/{}/index.json", package.to_ascii_lowercase())))
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    fn probe_path(&self, _listing_path: &str, package: &str, version: &str) -> Option<String> {
        let (package, version) = (package.to_ascii_lowercase(), spelled(version));
        (is_id(&package) && is_exact(&version)).then(|| file_path(&package, &version))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let doc = Entries::parse(body)?;
        let releases = match doc.get("versions") {
            Some(list) => json::items(list)?.into_iter().map(|v| Some(release(&json::string(v)?, None))).collect::<Option<Vec<_>>>()?,
            None => {
                let mut all = Vec::new();
                leaves(doc.get("items")?, &mut all)?;
                all.into_iter().map(detailed).collect::<Option<_>>()?
            }
        };
        Some(Listing { last_change: None, releases })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let mut hidden = hidden.iter();
        let mut out = Vec::with_capacity(body.len());
        if let Some(list) = doc.get("versions") {
            let left: Vec<_> = json::items(list)?.into_iter().zip(hidden).filter(|(_, h)| !**h).map(|(v, _)| v).collect();
            let mut w = Writer::open(&mut out);
            w.raw("versions", &format!("[{}]", left.join(",")));
            w.close();
            return Some(out);
        }
        let items = doc.get("items")?;
        let mut left = Vec::with_capacity(items.len());
        let count = kept(items, &mut hidden, &mut left)?;
        // The count of a page is that of its versions, the one of the whole is that of the pages.
        let page = json::items(items)?.first().is_some_and(|i| Entries::of(i).is_some_and(|e| e.get("catalogEntry").is_some()));
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            match key.as_ref() {
                "items" => w.key(key).extend_from_slice(&left),
                "count" if page => w.raw(key, &count.to_string()),
                _ => w.raw(key, value),
            }
        }
        w.close();
        Some(out)
    }

    fn registries(&self) -> &'static [Registry] {
        &[]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["packages.lock.json", "packages.config"]
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
        if file == "packages.config" {
            let text = String::from_utf8_lossy(body);
            let elements = text.split("<package").skip(1).filter_map(|e| e.split('>').next());
            return pins(elements.filter_map(|e| Some((attribute(e, "id")?.to_owned(), attribute(e, "version")?.to_owned()))));
        }
        let Ok(lock) = serde_json::from_slice::<Lock>(body) else { return Vec::new() };
        let all = lock.dependencies.into_values().flatten();
        // A project next to this one is no package.
        pins(all.filter(|(_, d)| d.kind != "Project").filter_map(|(id, d)| Some((id, d.resolved?))))
    }

    fn caches(&self) -> &'static [Cache] {
        &[Cache { folder: ".nuget/packages", depth: 2, read: Read::Nothing }]
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        let mut parts = path.split('/');
        let (id, version, file) = (parts.next()?, parts.next()?, parts.next()?);
        (parts.next().is_none() && is_id(id) && is_exact(version) && file == format!("{id}.{version}.nupkg"))
            .then(|| Pin { package: id.into(), version: version.into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&NuGet, API, path)
    }
    fn file(package: &str, version: &str, file: &str) -> Request {
        Request::Artifact { package: package.into(), version: version.into(), file: file.into() }
    }

    #[test]
    fn every_path_to_a_package_is_checked() {
        let found = file("newtonsoft.json", "13.0.3", "newtonsoft.json.13.0.3.nupkg");
        for same in [
            "/v3-flatcontainer/newtonsoft.json/13.0.3/newtonsoft.json.13.0.3.nupkg",
            "/packages/newtonsoft.json.13.0.3.nupkg",
            "/packages/newtonsoft.json.13.0.3.nupkg?packageVersion=13.0.3",
            "/packages/Newtonsoft.Json.13.0.3.nupkg",
        ] {
            assert_eq!(what(same), found, "{same}");
        }
        assert_eq!(what("/packages/a.v4.1.0.0-rc.1.nupkg"), file("a.v4", "1.0.0-rc.1", "a.v4.1.0.0-rc.1.nupkg"));
        assert_eq!(what("/packages/log4net.2.0.15.nupkg"), file("log4net", "2.0.15", "log4net.2.0.15.nupkg"));
        let listing = Request::Listing { package: "a.b".into(), checksum: None };
        for path in [
            "/v3-flatcontainer/a.b/index.json",
            "/v3/registration5-gz-semver2/a.b/index.json",
            "/v3/registration5-semver1/A.B/index.json",
            "/v3/registration5-gz-semver2/a.b/page/1.0.0/2.0.0.json",
        ] {
            assert_eq!(what(path), listing, "{path}");
        }
        for pass in ["/v3/index.json", "/v3-flatcontainer/a.b/1.0.0/a.b.nuspec", "/v3/registration5-gz-semver2/a.b/1.0.0.json"] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in [
            "//v3-flatcontainer/a/1.0.0/a.1.0.0.nupkg",
            "/v3-flatcontainer/a/1.0.0/b.1.0.0.nupkg",
            "/v3-flatcontainer/a/1.0/a.1.0.nupkg",
            "/v3-flatcontainer/a/1.0.0/a.1.0.0.NUPKG",
            "/packages/a.nupkg",
            "/elsewhere/a.1.0.0.nupkg",
            "/packages/a.1.0.0.snupkg",
        ] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
    }

    #[test]
    fn versions_are_ordered_as_nuget_orders_them() {
        let ordered = ["1.0.0-alpha", "1.0.0-BETA", "1.0.0-rc.1", "1.0.0", "1.0.0.1", "1.0.1", "1.9.0", "1.10.0"];
        for pair in ordered.windows(2) {
            assert_eq!(NuGet.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
        assert_eq!(NuGet.compare("1.0.0.0", "1.0"), Ordering::Equal);
        assert_eq!(NuGet.compare("1.0.0-Beta+abc", "1.0.0-beta"), Ordering::Equal);
    }

    #[test]
    fn hides_versions_of_both_listings() {
        let flat = br#"{"versions":["1.0.0","2.0.0","3.0.0-Beta"]}"#;
        let listing = NuGet.parse(flat).unwrap();
        assert_eq!(listing.releases.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["1.0.0", "2.0.0", "3.0.0-beta"]);
        assert_eq!(NuGet.hide(flat, &[false, true, false]).unwrap(), br#"{"versions":["1.0.0","3.0.0-Beta"]}"#);

        let leaf = |v: &str, at: &str| format!(r#"{{"catalogEntry":{{"version":"{v}","published":"{at}"}},"packageContent":"x"}}"#);
        let (a, b, c) = (
            leaf("1.0.0", "2020-01-01T00:00:00+00:00"),
            leaf("2.0.0+abc", "1900-01-01T00:00:00+00:00"),
            leaf("3.0.0", "2021-01-01T00:00:00.5+00:00"),
        );
        let index = format!(
            r#"{{"count":3,"items":[{{"count":2,"items":[{a},{b}],"lower":"1.0.0"}},{{"@id":"other"}},{{"count":1,"items":[{c}]}}]}}"#
        );
        let listing = NuGet.parse(index.as_bytes()).unwrap();
        let dates: Vec<_> = listing.releases.iter().map(|r| (r.version.as_str(), r.published)).collect();
        assert_eq!(dates, [("1.0.0", Some(1_577_836_800)), ("2.0.0", None), ("3.0.0", Some(1_609_459_200))]);
        let out = String::from_utf8(NuGet.hide(index.as_bytes(), &[false, true, true]).unwrap()).unwrap();
        assert_eq!(
            out,
            format!(r#"{{"count":3,"items":[{{"count":1,"items":[{a}],"lower":"1.0.0"}},{{"@id":"other"}},{{"count":0,"items":[]}}]}}"#)
        );

        let page = format!(r#"{{"count":2,"items":[{a},{c}],"upper":"3.0.0"}}"#);
        assert_eq!(NuGet.parse(page.as_bytes()).unwrap().releases.len(), 2);
        let out = String::from_utf8(NuGet.hide(page.as_bytes(), &[true, false]).unwrap()).unwrap();
        assert_eq!(out, format!(r#"{{"count":1,"items":[{c}],"upper":"3.0.0"}}"#));
        assert_eq!(NuGet.parse(b"<html>"), None);
    }

    fn found(file: &str, body: &str) -> Vec<(String, String)> {
        NuGet.locked(file, body.as_bytes()).into_iter().map(|p| (p.package, p.version)).collect()
    }
    fn pair(package: &str, version: &str) -> (String, String) {
        (package.into(), version.into())
    }

    #[test]
    fn reads_lockfiles_and_the_cache() {
        let lock = r#"{"version":2,"dependencies":{"net8.0":{"Newtonsoft.Json":{"type":"Direct","requested":"[13.0.1, )","resolved":"13.0.1"},"Serilog":{"type":"Transitive","resolved":"4.0.0-Dev+7"},"mine":{"type":"Project"}},"net9.0":{"Newtonsoft.Json":{"type":"Direct","resolved":"13.0.1"}}}}"#;
        assert_eq!(found("packages.lock.json", lock), [pair("newtonsoft.json", "13.0.1"), pair("serilog", "4.0.0-dev")]);
        let config = "\u{feff}<?xml version=\"1.0\"?>\n<packages>\n  <package id=\"Newtonsoft.Json\" version=\"9.0.1\" targetFramework=\"net46\" />\n  <package targetFramework='net46' version='2.0' id='Old.Thing'/>\n</packages>";
        assert_eq!(found("packages.config", config), [pair("newtonsoft.json", "9.0.1"), pair("old.thing", "2.0")]);
        assert!(found("packages.lock.json", "nonsense").is_empty());
        let cache = &NuGet.caches()[0];
        let pin = NuGet.cached(cache, "a.b/1.0.0/a.b.1.0.0.nupkg", b"");
        assert_eq!(pin, Some(Pin { package: "a.b".into(), version: "1.0.0".into() }));
        assert_eq!(NuGet.cached(cache, "a.b/1.0.0/a.b.nuspec", b""), None);
    }
}

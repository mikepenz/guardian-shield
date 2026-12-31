//! Go modules from the module mirror, `proxy.golang.org`: `…/@v/list` names the versions, `…/@v/<version>.zip` is the code.
//!
//! `.info` and `.mod` files pass. `go` reads them also for versions that it does not take, and it cannot use a version
//! without the `.zip`, which is checked. It compares each download with `sum.golang.org` itself.
//!
//! The `Time` in an `.info` file is the one of the commit, which its author chooses. The age comes from the
//! `Last-Modified` of the `.mod` file, which is the moment the mirror first had the version.

use crate::{Cache, Dates, Ecosystem, Listing, Pin, Read, Registry, Release, Request, address};
use std::{borrow::Cow, cmp::Ordering};

pub struct Go;

const MIRROR: &str = "proxy.golang.org";
/// Real files are a few KB. Anyone can write one.
const LARGEST: usize = 4 << 20;
const PINS: usize = 10_000;
const LONGEST: usize = 300;

/// A module path or a version as the mirror writes it: `!a` for `A`. `None` for what it does not serve.
fn decode(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let mut out = String::with_capacity(text.len());
    while let Some(c) = chars.next() {
        out.push(match c {
            '!' => chars.next().filter(char::is_ascii_lowercase)?.to_ascii_uppercase(),
            'A'..='Z' => return None,
            c => c,
        });
    }
    is_path(&out).then_some(out)
}

fn encode(text: &str) -> Option<String> {
    is_path(text).then(|| {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if c.is_ascii_uppercase() {
                out.push('!');
            }
            out.push(c.to_ascii_lowercase());
        }
        out
    })
}

/// The characters that module paths and versions are made of.
fn is_path(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= LONGEST
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
        && !text.split('/').any(|p| matches!(p, "" | "." | ".."))
}

/// The parts of a version, also of the short forms that advisories use, such as `0.46`.
struct Version<'a> {
    numbers: Vec<&'a str>,
    pre: Option<&'a str>,
}

impl<'a> Version<'a> {
    /// What a short form leaves out is zero.
    fn number(&self, i: usize) -> &'a str {
        self.numbers.get(i).copied().unwrap_or("0")
    }
}

fn version(text: &str) -> Option<Version<'_>> {
    let text = text.strip_prefix('v').unwrap_or(text);
    // What follows `+` does not count.
    let text = text.split('+').next().unwrap_or_default();
    let (core, pre) = text.split_once('-').map_or((text, None), |(c, p)| (c, Some(p)));
    let numbers: Vec<_> = core.split('.').collect();
    let valid = numbers.iter().all(|n| is_number(n)) && pre.is_none_or(|p| !p.is_empty());
    valid.then_some(Version { numbers, pre })
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Two numbers of any length.
fn number(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// A release counts more than what comes before it, and numbers less than words.
fn prerelease(a: Option<&str>, b: Option<&str>) -> Ordering {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none().cmp(&b.is_none()) };
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let order = match (a.next(), b.next()) {
            (Some(a), Some(b)) => match (is_number(a), is_number(b)) {
                (true, true) => number(a, b),
                (a_number, b_number) => b_number.cmp(&a_number).then_with(|| a.cmp(b)),
            },
            (a, b) => return a.is_some().cmp(&b.is_some()),
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The form that the mirror serves: `v1.2.3`, `v1.2.3-pre` or `v2.0.0+incompatible`.
fn is_canonical(text: &str) -> bool {
    let plain = text.strip_suffix("+incompatible").unwrap_or(text);
    plain.starts_with('v')
        && !plain.contains(['+', '/', '~', '_'])
        && is_path(plain)
        && version(plain).is_some_and(|v| v.numbers.len() == 3)
}

/// A module of the mirror, which has a domain in front. `go` itself and what is in it have none.
fn is_module(path: &str) -> bool {
    is_path(path) && path.split('/').next().is_some_and(|host| host.contains('.'))
}

fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body.split(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty())
}

/// One line of `go.mod` without its comment, in words.
fn words(line: &str) -> Vec<&str> {
    let line = line.split("//").next().unwrap_or_default();
    line.split_whitespace().map(|w| w.trim_matches(['"', '`'])).collect()
}

struct Replace<'a> {
    old: (&'a str, Option<&'a str>),
    /// `None` for a folder.
    new: Option<(&'a str, &'a str)>,
}

fn replacement<'a>(words: &[&'a str]) -> Option<Replace<'a>> {
    let arrow = words.iter().position(|w| *w == "=>")?;
    let old = match words[..arrow] {
        [path] => (path, None),
        [path, version] => (path, Some(version)),
        _ => return None,
    };
    let new = match words[arrow + 1..] {
        [path, version] => Some((path, version)),
        [_] => None,
        _ => return None,
    };
    Some(Replace { old, new })
}

/// What `go.mod` requires, after its replacements. Since Go 1.17 that is every module that the build needs.
fn modules(text: &str) -> Vec<Pin> {
    let (mut required, mut replaced, mut block) = (Vec::new(), Vec::new(), None);
    for line in text.lines() {
        let all = words(line);
        let (verb, rest) = match (block, all.as_slice()) {
            (Some(_), [")", ..]) => {
                block = None;
                continue;
            }
            (Some(verb), rest) => (verb, rest),
            (None, [verb, "("]) => {
                block = Some(*verb);
                continue;
            }
            (None, [verb, rest @ ..]) => (*verb, rest),
            (None, []) => continue,
        };
        match (verb, rest) {
            ("require", [path, version]) if required.len() < PINS => required.push((*path, *version)),
            ("replace", rest) if replaced.len() < PINS => replaced.extend(replacement(rest)),
            _ => {}
        }
    }
    replaced.sort_by_key(|r: &Replace| r.old);
    let find = |old: (&str, Option<&str>)| replaced.binary_search_by(|r| r.old.cmp(&old)).ok().map(|i| &replaced[i]);
    let used = required.into_iter().filter_map(|(path, version)| {
        // The one for this version wins over the one for all.
        match find((path, Some(version))).or_else(|| find((path, None))) {
            Some(r) => r.new,
            None => Some((path, version)),
        }
    });
    let mut pins: Vec<_> = used
        .filter(|(path, version)| is_module(path) && is_canonical(version))
        .map(|(path, version)| Pin { package: path.into(), version: version.into() })
        .collect();
    pins.sort_unstable();
    pins.dedup();
    pins
}

impl Ecosystem for Go {
    fn id(&self) -> &'static str {
        "go"
    }
    fn name(&self) -> &'static str {
        "Go"
    }
    fn osv(&self) -> &'static str {
        "Go"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[MIRROR]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["go.mod"]
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let path = path.strip_prefix('/').unwrap_or(path);
        // The mirror has everything also below this, without fetching what it does not have yet.
        let path = path.strip_prefix("cached-only/").unwrap_or(path);
        if path.starts_with("sumdb/") {
            return Request::Other;
        }
        let Some((module, file)) = path.split_once("/@v/") else {
            // Nothing else gives out code.
            let code = path.trim_end_matches('/').to_ascii_lowercase().ends_with(".zip");
            return if code { Request::Unrecognized } else { Request::Other };
        };
        let Some(package) = decode(module) else { return Request::Unrecognized };
        if file == "list" {
            return Request::Listing { package, checksum: None };
        }
        if !file.contains('/') && (file.ends_with(".info") || file.ends_with(".mod")) {
            return Request::Other;
        }
        match file.strip_suffix(".zip").and_then(decode).filter(|v| is_canonical(v)) {
            Some(version) => Request::Artifact { package, version, file: file.into() },
            None => Request::Unrecognized,
        }
    }

    fn sought(&self, path: &str) -> Option<(String, Option<String>)> {
        let path = path.strip_prefix('/').unwrap_or(path);
        let path = path.strip_prefix("cached-only/").unwrap_or(path);
        if let Some(module) = path.strip_suffix("/@latest") {
            return Some((decode(module)?, None));
        }
        let (module, file) = path.split_once("/@v/")?;
        let version = file.rsplit_once('.').filter(|(_, kind)| matches!(*kind, "info" | "mod" | "zip"));
        // A branch or a commit is no version that a report could name.
        Some((decode(module)?, version.and_then(|(v, _)| decode(v)).filter(|v| is_canonical(v))))
    }

    fn compare(&self, a: &str, b: &str) -> Ordering {
        match (version(a), version(b)) {
            (Some(a), Some(b)) => {
                let longest = a.numbers.len().max(b.numbers.len());
                let numbers = (0..longest).map(|i| number(a.number(i), b.number(i))).find(|o| o.is_ne());
                numbers.unwrap_or_else(|| prerelease(a.pre, b.pre))
            }
            // Text that is not a version sorts first.
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => a.cmp(b),
        }
    }
    fn is_version(&self, text: &str) -> bool {
        text.len() <= LONGEST && version(text).is_some_and(|v| v.numbers.len() >= 2)
    }
    fn is_preview(&self, text: &str) -> bool {
        text.split('+').next().is_some_and(|v| v.contains('-'))
    }
    /// Advisories write versions without the `v` that `go` insists on.
    fn advisory_version(&self, version: String) -> String {
        if version.starts_with(|c: char| c.is_ascii_digit()) { format!("v{version}") } else { version }
    }
    fn publisher(&self, package: &str) -> String {
        let mut parts = package.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(host @ ("github.com" | "gitlab.com" | "bitbucket.org" | "codeberg.org" | "golang.org")), Some(owner), Some(_)) => {
                format!("{host}/{owner}/*")
            }
            _ => package.to_owned(),
        }
    }

    fn page(&self, package: &str, version: &str) -> String {
        let at = if version.is_empty() { package.to_owned() } else { format!("{package}@{version}") };
        address("https://pkg.go.dev", &[&at])
    }

    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        Some((MIRROR, format!("/{}/@v/list", encode(package)?)))
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    fn probe_path(&self, _listing_path: &str, package: &str, version: &str) -> Option<String> {
        Some(format!("/{}/@v/{}.mod", encode(package)?, encode(version)?))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let releases = lines(body).map(|line| {
            let version = std::str::from_utf8(line).ok()?.split_whitespace().next()?;
            is_canonical(version).then(|| Release { version: version.into(), file: None, published: None })
        });
        Some(Listing { last_change: None, releases: releases.collect::<Option<_>>()? })
    }
    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(body.len());
        for (line, _) in lines(body).zip(hidden).filter(|(_, hidden)| !**hidden) {
            out.extend_from_slice(line);
            out.push(b'\n');
        }
        Some(out)
    }

    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[("_go", MIRROR)]
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["go.mod"]
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        let text = if body.len() <= LARGEST { String::from_utf8_lossy(body) } else { Cow::Borrowed("") };
        modules(&text)
    }

    fn caches(&self) -> &'static [Cache] {
        &[Cache { folder: "go/pkg/mod/cache/download", depth: 12, read: Read::Nothing }]
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        let (module, file) = path.split_once("/@v/")?;
        let version = decode(file.strip_suffix(".zip")?).filter(|v| is_canonical(v))?;
        Some(Pin { package: decode(module)?, version })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Go, MIRROR, path)
    }
    fn listing(package: &str) -> Request {
        Request::Listing { package: package.into(), checksum: None }
    }
    fn zip(package: &str, version: &str, file: &str) -> Request {
        Request::Artifact { package: package.into(), version: version.into(), file: file.into() }
    }

    #[test]
    fn only_the_list_and_the_code_are_checked() {
        assert_eq!(what("/rsc.io/quote/@v/list"), listing("rsc.io/quote"));
        assert_eq!(what("/github.com/!burnt!sushi/toml/@v/list"), listing("github.com/BurntSushi/toml"));
        assert_eq!(what("/rsc.io/quote/@v/v1.5.2.zip"), zip("rsc.io/quote", "v1.5.2", "v1.5.2.zip"));
        assert_eq!(what("/a.io/b/v2/@v/v2.0.0-!r!c.1.zip"), zip("a.io/b/v2", "v2.0.0-RC.1", "v2.0.0-!r!c.1.zip"));
        let pseudo = "v0.0.0-20220314234659-1baeb1ce4c0b";
        assert_eq!(what(&format!("/a.io/b/@v/{pseudo}.zip")), zip("a.io/b", pseudo, &format!("{pseudo}.zip")));
        assert_eq!(what("/a.io/b/@v/v2.0.0+incompatible.zip"), zip("a.io/b", "v2.0.0+incompatible", "v2.0.0+incompatible.zip"));
        for pass in [
            "/rsc.io/quote/@v/v1.5.2.info",
            "/rsc.io/quote/@v/v1.5.2.mod",
            "/rsc.io/quote/@v/master.info",
            "/rsc.io/quote/@latest",
            "/sumdb/sum.golang.org/supported",
            "/",
        ] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
    }

    #[test]
    fn other_spellings_of_the_code_are_no_way_around() {
        // The mirror serves these like the plain ones.
        let code = zip("rsc.io/quote", "v1.5.2", "v1.5.2.zip");
        for same in ["/cached-only/rsc.io/quote/@v/v1.5.2.zip", "/rsc.io/quote/%40v/v1.5.2%2ezip", "/rsc.io/quote/@v/v1.5.2.zip?x=1"] {
            assert_eq!(what(same), code, "{same}");
        }
        for odd in [
            "/RSC.io/quote/@v/v1.5.2.zip",
            "/rsc.io/quote/@v/V1.5.2.zip",
            "/rsc.io/quote/@v/v1.5.2.ZIP",
            "/rsc.io/quote/@v/v1.5.2.zip/",
            "/rsc.io/quote/@v/v1.5.zip",
            "/rsc.io/quote/@v/master.zip",
            "/rsc.io/quote/@v/v1.5.2+foo.zip",
            "/rsc.io/quote/@v/x/v1.5.2.info",
            "/rsc.io/quote/v1.5.2.zip",
            "/rsc.io/!1/@v/list",
            "/rsc.io/../quote/@v/list",
            "//rsc.io/quote/@v/list",
        ] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
    }

    #[test]
    fn versions_are_ordered_as_go_orders_them() {
        let ordered = [
            "v0.0.0-20180101000000-aaaaaaaaaaaa",
            "v0.0.0-20220101000000-bbbbbbbbbbbb",
            "0.4.4",
            "0.4.4.3",
            "0.46",
            "v1.0.0-1",
            "v1.0.0-alpha",
            "v1.0.0-alpha.1",
            "v1.0.0-alpha.beta",
            "v1.0.0-rc.2",
            "v1.0.0-rc.10",
            "v1.0.0",
            "v1.2.3",
            "v1.10.0",
            "v2.0.0+incompatible",
            "v10000000000000000000000.0.0",
        ];
        for pair in ordered.windows(2) {
            assert_eq!(Go.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
            assert_eq!(Go.compare(pair[1], pair[0]), Ordering::Greater, "{pair:?}");
        }
        assert_eq!(Go.compare("v1.2.0", "1.2"), Ordering::Equal);
        assert_eq!(Go.compare("v2.0.0+incompatible", "2.0.0"), Ordering::Equal);
        assert!(Go.is_preview("v1.0.0-rc.1") && !Go.is_preview("v3.0.0+security-01"));
        assert!(Go.is_version("v1.2.3") && !Go.is_version("latest") && !Go.is_version("v1"));
        assert_eq!(Go.advisory_version("1.2.3".into()), "v1.2.3");
        assert_eq!(Go.advisory_version("v1.2.3".into()), "v1.2.3");
    }

    #[test]
    fn hides_lines_of_the_list() {
        let body = b"v1.0.0\n\nv1.2.0\nv1.1.0";
        let listing = Go.parse(body).unwrap();
        assert_eq!(listing.releases.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["v1.0.0", "v1.2.0", "v1.1.0"]);
        assert_eq!(Go.hide(body, &[false, true, false]).unwrap(), b"v1.0.0\nv1.1.0\n");
        assert_eq!(Go.parse(b"").unwrap().releases, []);
        assert_eq!(Go.parse(b"<html>"), None);
        assert_eq!(Go.listing_url("github.com/BurntSushi/toml"), Some((MIRROR, "/github.com/!burnt!sushi/toml/@v/list".into())));
        assert_eq!(Go.listing_url("a.io/b?c"), None);
        let probe = Go.probe_path("/a.io/!b/@v/list", "a.io/B", "v1.0.0-RC.1");
        assert_eq!(probe.as_deref(), Some("/a.io/!b/@v/v1.0.0-!r!c.1.mod"));
    }

    fn pins(body: &str) -> Vec<(String, String)> {
        Go.locked("go.mod", body.as_bytes()).into_iter().map(|p| (p.package, p.version)).collect()
    }
    fn pair(package: &str, version: &str) -> (String, String) {
        (package.into(), version.into())
    }

    #[test]
    fn reads_what_go_mod_requires() {
        let body = r#"module example.com/mine

go 1.25.0

toolchain go1.25.1

require "github.com/a/quoted" v1.0.0

require (
	github.com/BurntSushi/toml v1.4.0
	golang.org/x/text v0.3.0 // indirect
	gopkg.in/yaml.v3 v3.0.1
	github.com/a/folder v1.0.0
	github.com/a/moved v1.0.0
	github.com/a/one v1.0.0
	github.com/a/two v2.0.0+incompatible
	// require github.com/a/comment v1.0.0
)

replace github.com/a/folder => ../folder

replace (
	github.com/a/moved => github.com/b/fork v1.0.1
	github.com/a/one v0.9.0 => github.com/b/other v1.0.0
	github.com/a/two => github.com/b/all v1.0.0
	github.com/a/two v2.0.0+incompatible => github.com/b/this v2.0.1+incompatible
)

exclude github.com/a/excluded v1.0.0

retract (
	v0.0.1 // broken
)

tool golang.org/x/tools/cmd/stringer
"#;
        assert_eq!(
            pins(body),
            [
                pair("github.com/BurntSushi/toml", "v1.4.0"),
                pair("github.com/a/one", "v1.0.0"),
                pair("github.com/a/quoted", "v1.0.0"),
                pair("github.com/b/fork", "v1.0.1"),
                pair("github.com/b/this", "v2.0.1+incompatible"),
                pair("golang.org/x/text", "v0.3.0"),
                pair("gopkg.in/yaml.v3", "v3.0.1"),
            ]
        );
        assert!(pins("require (\n\tfmt v1.0.0\n\ta.io/b latest\n)").is_empty());
        assert!(pins(&format!("require a.io/b v1.0.0\n{}", " ".repeat(LARGEST))).is_empty());
    }

    #[test]
    fn knows_the_cache_and_whom_to_trust() {
        let cache = &Go.caches()[0];
        let pin = Go.cached(cache, "github.com/!burnt!sushi/toml/@v/v1.4.0.zip", b"");
        assert_eq!(pin, Some(Pin { package: "github.com/BurntSushi/toml".into(), version: "v1.4.0".into() }));
        for other in ["github.com/a/b/@v/v1.4.0.mod", "sumdb/sum.golang.org/tile/8/0/001", "github.com/a/b/@v/v1.4.0.ziphash"] {
            assert_eq!(Go.cached(cache, other, b""), None, "{other}");
        }
        assert_eq!(Go.publisher("github.com/a/b"), "github.com/a/*");
        assert_eq!(Go.publisher("golang.org/x/text"), "golang.org/x/*");
        assert_eq!(Go.publisher("rsc.io/quote"), "rsc.io/quote");
        assert_eq!(Go.page("github.com/a/b", "v1.0.0"), "https://pkg.go.dev/github.com/a/b@v1.0.0");
    }
}

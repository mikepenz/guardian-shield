//! PHP packages from Packagist, used by `composer`.
//!
//! Only the list of a package comes through us: Composer downloads the package itself from where its code is kept,
//! which is mostly GitHub. So a version that may not be used is left out of the list, and `composer update` and
//! `require` choose another one. An install from a `composer.lock` that names it already is not held back; the lockfile
//! is only checked afterwards.
//!
//! The date of a version is `published-time`, which Packagist sets and which Composer names as the one that the author
//! of a package cannot choose. Branches (`dev-…`) have a list of their own, which passes as it is.

mod pins;
use crate::{
    Ecosystem, Listing, Open, Pin, Registry, Release, Request, address,
    json::{self, Entries, Writer},
    text,
};
use serde::Deserialize;
use std::{borrow::Cow, cmp::Ordering};

pub struct Composer;

const HOSTS: [&str; 1] = ["repo.packagist.org"];
/// Real lockfiles are a few hundred KB.
const LARGEST: usize = 16 << 20;
const PINS: usize = 20_000;
const UNSET: &str = "\"__unset\"";

/// One part of a name: `vendor` or `package`.
fn is_part(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn is_name(name: &str) -> bool {
    name.split_once('/').is_some_and(|(vendor, package)| is_part(vendor) && is_part(package))
}

/// A version as Composer orders them: up to four numbers, and how far from a release it is.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Version<'a> {
    numbers: [Number<'a>; 4],
    /// `dev`, `alpha`, `beta`, `RC`, a release, and a patch of it.
    stability: u8,
    of_that: Number<'a>,
    /// `-dev` after it all comes before the same without.
    finished: bool,
}

const RELEASE: u8 = 4;

/// Digits of any length, ordered as the number.
#[derive(PartialEq, Eq, Default, Clone, Copy)]
struct Number<'a>(&'a str);

impl Ord for Number<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        text::number(self.0, other.0)
    }
}
impl PartialOrd for Number<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn digits(text: &str) -> (Number<'_>, &str) {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    (Number(&text[..end]), &text[end..])
}

/// The rest without one of `.`, `-` and `_` in front.
fn parted(text: &str) -> &str {
    text.strip_prefix(['.', '-', '_']).unwrap_or(text)
}

fn version(text: &str) -> Option<Version<'_>> {
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let text = text.split('+').next().unwrap_or_default();
    let cut = text.len().checked_sub(4).filter(|at| text.get(*at..).is_some_and(|e| e.eq_ignore_ascii_case("-dev")));
    let (text, finished) = cut.map_or((text, true), |at| (&text[..at], false));
    let mut numbers = [Number::default(); 4];
    let mut rest = text;
    for (i, number) in numbers.iter_mut().enumerate() {
        let after = if i == 0 { Some(rest) } else { rest.strip_prefix('.') };
        let Some(after) = after.filter(|a| a.starts_with(|c: char| c.is_ascii_digit())) else { break };
        (*number, rest) = digits(after);
    }
    if numbers[0].0.is_empty() {
        return None;
    }
    let (mut stability, mut of_that) = (RELEASE, Number::default());
    if !rest.is_empty() {
        let tail = parted(rest);
        let end = tail.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(tail.len());
        stability = match tail[..end].to_ascii_lowercase().as_str() {
            "dev" => 0,
            "alpha" | "a" => 1,
            "beta" | "b" => 2,
            "rc" => 3,
            "stable" => RELEASE,
            "patch" | "pl" | "p" => 5,
            _ => return None,
        };
        let (number, more) = digits(parted(&tail[end..]));
        if !more.is_empty() {
            return None;
        }
        of_that = number;
    }
    // `-dev` with nothing before it is the earliest stage there is.
    if !finished && rest.is_empty() {
        stability = 0;
    }
    Some(Version { numbers, stability, of_that, finished })
}

type Fields<'a> = Vec<(Cow<'a, str>, &'a str)>;

/// Applies one entry of a minified list to the version before it.
fn apply<'a>(full: &mut Fields<'a>, entry: Entries<'a>) {
    for (key, value) in entry.0 {
        let at = full.iter().position(|(k, _)| *k == key);
        match at {
            Some(i) if value == UNSET => drop(full.remove(i)),
            Some(i) => full[i].1 = value,
            None if value == UNSET => {}
            None => full.push((key, value)),
        }
    }
}

/// Writes what an entry changes of the one written before it.
fn difference(out: &mut Vec<u8>, sent: &Fields, full: &Fields) {
    let mut w = Writer::open(out);
    for (key, value) in full {
        if sent.iter().all(|(k, v)| k != key || v != value) {
            w.raw(key, value);
        }
    }
    for (key, _) in sent {
        if full.iter().all(|(k, _)| k != key) {
            w.raw(key, UNSET);
        }
    }
    w.close();
}

/// Whether each entry only holds what differs from the one before it.
fn is_minified(doc: &Entries) -> bool {
    doc.get("minified") == Some("\"composer/2.0\"")
}

#[derive(Deserialize)]
struct Lock {
    #[serde(default)]
    packages: Vec<Locked>,
    #[serde(default, rename = "packages-dev")]
    dev: Vec<Locked>,
}

#[derive(Deserialize)]
struct Locked {
    name: String,
    version: String,
    #[serde(rename = "notification-url")]
    notify: Option<String>,
}

impl Ecosystem for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }
    fn name(&self) -> &'static str {
        "PHP"
    }
    fn osv(&self) -> &'static str {
        "Packagist"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["composer.json"]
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
            ["p2", vendor, file] => match file.strip_suffix(".json") {
                Some(package) if package.ends_with("~dev") => Request::Other,
                Some(package) if is_part(vendor) && is_part(package) => {
                    Request::Listing { package: format!("{vendor}/{package}").to_ascii_lowercase(), checksum: None }
                }
                _ => Request::Unrecognized,
            },
            ["p2", ..] => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_ascii_lowercase()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        match (version(a), version(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (a_is, b_is) => a_is.is_some().cmp(&b_is.is_some()).then_with(|| a.cmp(b)),
        }
    }
    fn is_version(&self, text: &str) -> bool {
        text.len() <= 128 && version(text).is_some()
    }
    fn is_preview(&self, text: &str) -> bool {
        version(text).is_none_or(|v| v.stability < RELEASE || !v.finished)
    }

    fn page(&self, package: &str, _version: &str) -> String {
        address("https://packagist.org/packages", &package.split('/').collect::<Vec<_>>())
    }
    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        is_name(package).then(|| (HOSTS[0], format!("/p2/{}.json", package.to_ascii_lowercase())))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let doc = Entries::parse(body)?;
        let minified = is_minified(&doc);
        let mut releases = Vec::new();
        for (_, list) in &Entries::of(doc.get("packages")?)?.0 {
            let (mut name, mut published) = (None, None);
            for item in json::items(list)? {
                let entry = Entries::of(item)?;
                if !minified {
                    (name, published) = (None, None);
                }
                name = entry.get("version").or(name);
                published = entry.get("published-time").or(published);
                let version = json::string(name?)?;
                let date = published.and_then(json::string).and_then(|t| text::utc(&t));
                releases.push(Release { version, file: None, published: date });
            }
        }
        Some(Listing { last_change: None, releases })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let doc = Entries::parse(body)?;
        let minified = is_minified(&doc);
        let packages = Entries::of(doc.get("packages")?)?;
        let mut hidden = hidden.iter();
        let mut out = Vec::with_capacity(body.len());
        let mut w = Writer::open(&mut out);
        for (key, value) in &doc.0 {
            if key != "packages" {
                w.raw(key, value);
                continue;
            }
            let mut inner = Writer::open(w.key(key));
            for (name, list) in &packages.0 {
                let out = inner.key(name);
                out.push(b'[');
                let (mut full, mut sent) = (Fields::new(), Fields::new());
                let mut any = false;
                for item in json::items(list)? {
                    let keep = !*hidden.next()?;
                    // Every entry counts, since the later ones build on it.
                    if minified {
                        apply(&mut full, Entries::of(item)?);
                    }
                    if !keep {
                        continue;
                    }
                    if std::mem::replace(&mut any, true) {
                        out.push(b',');
                    }
                    if minified {
                        difference(out, &sent, &full);
                        sent.clone_from(&full);
                    } else {
                        out.extend_from_slice(item.as_bytes());
                    }
                }
                out.push(b']');
            }
            inner.close();
        }
        w.close();
        Some(out)
    }

    fn registries(&self) -> &'static [Registry] {
        &[]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["composer.lock"]
    }
    // Only what came from Packagist: another repository may have its own package under the same name.
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let Ok(lock) = serde_json::from_slice::<Lock>(body) else { return Vec::new() };
        let ours = lock.packages.into_iter().chain(lock.dev).filter(|p| {
            p.notify.as_deref().is_some_and(|url| url.starts_with("https://packagist.org/"))
                && is_name(&p.name)
                && self.is_version(&p.version)
        });
        let mut pins: Vec<_> = ours.take(PINS).map(|p| Pin { package: p.name.to_ascii_lowercase(), version: p.version }).collect();
        pins.sort_unstable();
        pins.dedup();
        pins
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Composer, "repo.packagist.org", path)
    }

    #[test]
    fn knows_the_lists_of_packages() {
        let listing = Request::Listing { package: "psr/log".into(), checksum: None };
        for path in ["/p2/psr/log.json", "/p2/PSR/Log.json", "/p2/psr%2Flog.json"] {
            assert_eq!(what(path), listing, "{path}");
        }
        for pass in ["/packages.json", "/p2/psr/log~dev.json", "/lists/all/summary.json"] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in ["//p2/psr/log.json", "/p2/psr/log", "/p2/psr/log.json/x", "/p2/log.json"] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
    }

    #[test]
    fn versions_are_ordered_as_composer_orders_them() {
        let ordered = [
            "0.9",
            "1.0.0-dev",
            "1.0.0-alpha1",
            "1.0.0-alpha.2",
            "v1.0.0-beta1",
            "1.0.0-RC1-dev",
            "1.0.0-RC1",
            "1.0.0",
            "1.0.0-p1",
            "1.0.0.1",
            "1.9.0",
            "v1.10.0",
        ];
        for pair in ordered.windows(2) {
            assert_eq!(Composer.compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
        assert_eq!(Composer.compare("v2.0", "2.0.0.0"), Ordering::Equal);
        assert!(Composer.is_preview("1.0.0-RC1") && !Composer.is_preview("1.0.0-patch1"));
        assert!(!Composer.is_version("dev-main") && !Composer.is_version("1.0.x-dev"));
    }

    const MINIFIED: &str = r#"{"minified":"composer/2.0","packages":{"a/b":[{"name":"a/b","version":"3.0.0","published-time":"2026-01-03T00:00:00+00:00","require":{"php":">=8"},"license":["MIT"]},{"version":"2.0.0","published-time":"2026-01-02T00:00:00+00:00","license":"__unset"},{"version":"1.1.0","suggest":{"x":"y"}},{"version":"1.0.0","published-time":"2026-01-01T00:00:00+00:00","require":{"php":">=7"},"suggest":"__unset"}]},"security-advisories":[]}"#;

    /// Every version in full, as Composer reads the list.
    fn expanded(body: &[u8]) -> Vec<serde_json::Map<String, serde_json::Value>> {
        let doc: serde_json::Value = serde_json::from_slice(body).unwrap();
        let mut full = serde_json::Map::new();
        let apply = |entry: &serde_json::Value| {
            for (key, value) in entry.as_object().unwrap() {
                if value == "__unset" {
                    full.remove(key)
                } else {
                    full.insert(key.clone(), value.clone())
                };
            }
            full.clone()
        };
        doc["packages"]["a/b"].as_array().unwrap().iter().map(apply).collect()
    }

    #[test]
    fn hides_versions_and_keeps_the_others_as_they_were() {
        let listing = Composer.parse(MINIFIED.as_bytes()).unwrap();
        let read: Vec<_> = listing.releases.iter().map(|r| (r.version.as_str(), r.published.map(|d| d / 86_400))).collect();
        // 1.1.0 has the date of the one before it, as every field that an entry leaves out.
        assert_eq!(read, [("3.0.0", Some(20_456)), ("2.0.0", Some(20_455)), ("1.1.0", Some(20_455)), ("1.0.0", Some(20_454))]);
        let all = expanded(MINIFIED.as_bytes());
        for hidden in 0..16u8 {
            let mask: Vec<bool> = (0..4).map(|i| hidden >> i & 1 == 1).collect();
            let out = Composer.hide(MINIFIED.as_bytes(), &mask).unwrap();
            let left: Vec<_> = all.iter().zip(&mask).filter(|(_, h)| !**h).map(|(v, _)| v.clone()).collect();
            assert_eq!(expanded(&out), left, "{mask:?}");
        }
        let plain = br#"{"packages":{"a/b":[{"version":"2.0.0","published-time":"2026-01-02T00:00:00+00:00"},{"version":"1.0.0"}]}}"#;
        assert_eq!(Composer.parse(plain).unwrap().releases[1].published, None);
        assert_eq!(Composer.hide(plain, &[true, false]).unwrap(), br#"{"packages":{"a/b":[{"version":"1.0.0"}]}}"#);
    }

    #[test]
    fn reads_the_lockfile() {
        let lock = br#"{"packages":[{"name":"psr/log","version":"3.0.2","notification-url":"https://packagist.org/downloads/"},{"name":"acme/private","version":"1.0.0"},{"name":"a/branch","version":"dev-main","notification-url":"https://packagist.org/downloads/"}],"packages-dev":[{"name":"Symfony/Console","version":"v7.1.0","notification-url":"https://packagist.org/downloads/"}]}"#;
        let found: Vec<_> = Composer.locked("composer.lock", lock).into_iter().map(|p| (p.package, p.version)).collect();
        assert_eq!(found, [("psr/log".into(), "3.0.2".into()), ("symfony/console".into(), "v7.1.0".into())] as [(String, String); 2]);
    }
}

//! Apps, which Homebrew calls casks. They come from the servers of their makers, so they never pass through us. What
//! Homebrew keeps of a download is compared with the checksum in its public list, after the fact. The list names no
//! date of a release, so apps cannot wait.

use super::{Receipt, named};
use crate::{Listed, Outside, Pin};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

/// Sets apps apart from formulae, since some share a name.
const PREFIX: &str = "cask/";

pub(super) const OUTSIDE: Outside = Outside {
    list: "https://formulae.brew.sh/api/cask.json",
    downloads: "Library/Caches/Homebrew/Cask",
    files: "Library/Caches/Homebrew/downloads",
};

pub(super) fn is(package: &str) -> bool {
    package.starts_with(PREFIX)
}

pub(super) fn page(package: &str) -> Option<String> {
    let app = package.strip_prefix(PREFIX)?;
    Some(match app.split('/').collect::<Vec<_>>()[..] {
        [owner, tap, _] => crate::address("https://github.com", &[owner, &format!("homebrew-{tap}")]),
        _ => crate::address("https://formulae.brew.sh/cask", &[app]),
    })
}

/// An installed app: `jq/.metadata/INSTALL_RECEIPT.json` in the folder of all apps.
pub(super) fn installed(path: &str, body: &[u8]) -> Option<Pin> {
    let app = path.strip_suffix("/.metadata/INSTALL_RECEIPT.json")?;
    let source = serde_json::from_slice::<Receipt>(body).ok()?.source?;
    let version = source.version?.as_str()?.to_owned();
    let tap = source.tap.as_deref().filter(|t| *t != "homebrew/cask");
    let package = format!("{PREFIX}{}", named(tap.unwrap_or("homebrew/core"), app));
    (!app.contains('/') && !version.is_empty()).then_some(Pin { package, version })
}

/// The ending of a file name, which versions do not have: a short word, not a number.
fn without_ending(name: &str) -> &str {
    let ending = |e: &str| {
        e == "7z" || (e.len() <= 8 && e.starts_with(|c: char| c.is_ascii_alphabetic()) && e.bytes().all(|b| b.is_ascii_alphanumeric()))
    };
    match name.rsplit_once('.') {
        Some((before, last)) if ending(last) => before.strip_suffix(".tar").unwrap_or(before),
        _ => name,
    }
}

/// A download, such as `blender--5.3.1.dmg`. The name has no collection, which an installed app of the same name tells.
pub(super) fn downloaded(name: &str, installed: &[Pin]) -> Option<Pin> {
    let (app, rest) = name.split_once("--")?;
    let version = without_ending(rest);
    if app.is_empty() || version.is_empty() {
        return None;
    }
    let package = format!("{PREFIX}{app}");
    let same = |p: &&Pin| p.version == version && is(&p.package) && p.package.rsplit('/').next() == Some(app);
    let from_here = installed.iter().any(|p| p.package == package && p.version == version);
    let package = installed.iter().find(same).filter(|_| !from_here).map_or(package, |p| p.package.clone());
    Some(Pin { package, version: version.into() })
}

#[derive(Deserialize)]
struct App {
    token: String,
    // Not flattened, which would keep every other field of 8,000 apps while reading.
    version: Option<String>,
    sha256: Option<String>,
    /// What other systems get instead.
    #[serde(default)]
    variations: HashMap<String, Variant>,
    #[serde(default)]
    language_variations: Vec<Variant>,
}

#[derive(Deserialize)]
struct Variant {
    version: Option<String>,
    sha256: Option<String>,
}

pub(super) fn listed(body: &[u8]) -> Vec<Listed> {
    let Ok(apps) = serde_json::from_slice::<Vec<App>>(body) else { return Vec::new() };
    let mut all = Vec::with_capacity(apps.len());
    for app in apps {
        let Some(usual) = app.version.as_deref() else { continue };
        let first = Variant { version: None, sha256: app.sha256.clone() };
        let mut versions: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for v in [&first].into_iter().chain(app.variations.values()).chain(&app.language_variations) {
            let digests = versions.entry(v.version.as_deref().unwrap_or(usual)).or_default();
            // `no_check` is how the list says that there is none.
            if let Some(digest) = v.sha256.as_ref().filter(|d| super::is_digest(d) && !digests.contains(d)) {
                digests.push(digest.clone());
            }
        }
        all.extend(versions.into_iter().map(|(version, sha256)| Listed {
            package: format!("{PREFIX}{}", app.token),
            version: version.into(),
            sha256,
        }));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(package: &str, version: &str) -> Pin {
        Pin { package: package.into(), version: version.into() }
    }

    #[test]
    fn reads_the_names_of_downloads() {
        for (name, app, version) in [
            ("blender--5.3.1.dmg", "blender", "5.3.1"),
            ("app@latest--2.1.353", "app@latest", "2.1.353"),
            ("sdk--1.1.17205650", "sdk", "1.1.17205650"),
            ("tool--595.0.0.tar.gz", "tool", "595.0.0"),
            ("font--3.5.1.tar.xz", "font", "3.5.1"),
            ("box--3.10,3.10.0.90010.dmg", "box", "3.10,3.10.0.90010"),
            ("chat--19.1,9ab2d3.zip", "chat", "19.1,9ab2d3"),
            ("zip--1.0.7z", "zip", "1.0"),
        ] {
            assert_eq!(downloaded(name, &[]), Some(pin(&format!("cask/{app}"), version)), "{name}");
        }
        for name in ["", "--", "a--", "--1.dmg", "plain.dmg"] {
            assert_eq!(downloaded(name, &[]), None, "{name}");
        }
        let own = [pin("cask/someone/tap/live", "0.5")];
        assert_eq!(downloaded("live--0.5.tar.gz", &own), Some(pin("cask/someone/tap/live", "0.5")));
        assert_eq!(downloaded("live--0.6.tar.gz", &own), Some(pin("cask/live", "0.6")));
        assert_eq!(
            downloaded("live--0.5.zip", &[pin("cask/live", "0.5"), pin("cask/someone/tap/live", "0.5")]),
            Some(pin("cask/live", "0.5"))
        );
    }

    #[test]
    fn reads_receipts() {
        let receipt = |tap: &str| format!(r#"{{"source":{{"tap":"{tap}","version":"1,2"}},"time":1}}"#);
        assert_eq!(
            installed("blender/.metadata/INSTALL_RECEIPT.json", receipt("homebrew/cask").as_bytes()),
            Some(pin("cask/blender", "1,2"))
        );
        assert_eq!(
            installed("live/.metadata/INSTALL_RECEIPT.json", receipt("someone/tap").as_bytes()),
            Some(pin("cask/someone/tap/live", "1,2"))
        );
        for (path, body) in [
            ("a/1/INSTALL_RECEIPT.json", receipt("x/y")),
            ("a/.metadata/INSTALL_RECEIPT.json", "{}".into()),
            ("a/.metadata/config.json", receipt("x/y")),
        ] {
            assert_eq!(installed(path, body.as_bytes()), None, "{path}");
        }
        assert_eq!(page("cask/blender"), Some("https://formulae.brew.sh/cask/blender".into()));
        assert_eq!(page("cask/a/b/c"), Some("https://github.com/a/homebrew-b".into()));
        assert_eq!(page("jq"), None);
    }

    #[test]
    fn keeps_of_the_list_what_a_file_may_be() {
        let digest = |c: &str| c.repeat(64);
        let (a, b, c) = (digest("a"), digest("b"), digest("c"));
        let body = format!(
            r#"[{{"token":"one","version":"2","sha256":"{a}","url":"https://x","variations":{{"old":{{"sha256":"{b}"}},"older":{{"version":"1","sha256":"{c}"}},"same":{{"url":"y"}}}},
               "language_variations":[{{"sha256":"{c}"}}]}},{{"token":"two","version":"latest","sha256":"no_check"}},{{"token":"three","version":null,"sha256":null}}]"#
        );
        let entry = |package: &str, version: &str, sha256: &[&String]| Listed {
            package: package.into(),
            version: version.into(),
            sha256: sha256.iter().map(|d| (*d).clone()).collect(),
        };
        assert_eq!(
            listed(body.as_bytes()),
            [entry("cask/one", "1", &[&c]), entry("cask/one", "2", &[&a, &b, &c]), entry("cask/two", "latest", &[])]
        );
        assert_eq!(listed(b"{}"), []);
    }
}

//! The settings of pnpm. Version 11 moved them from the files of npm to a file of its own.

pub mod age;
pub mod scripts;
pub mod sources;

use super::{package, proxy::Proxy};
use crate::Mac;
use guardian_format::{Settings, npmrc, yaml};
use std::io;

/// Its own file, until version 10 and since.
const OLD: &str = "Library/Preferences/pnpm/rc";
const NEW: &str = "Library/Preferences/pnpm/config.yaml";

pub struct Pnpm {
    /// `None` if it could not be read.
    pub version: Option<(u32, u32)>,
    /// Under the names of the current version.
    pub settings: Settings,
}

impl Pnpm {
    pub fn there(mac: &Mac) -> bool {
        mac.program("pnpm").is_some()
    }

    pub fn read(mac: &Mac) -> io::Result<Self> {
        let version = mac.program("pnpm").and_then(|p| package::of(&p, "pnpm")).map(|p| p.version);
        let settings = if version.is_some_and(|v| v.0 <= 10) {
            let mut all = Vec::new();
            // The last one wins, and the file of npm wins over pnpm's own.
            for file in [OLD, ".npmrc"] {
                if let Some(text) = mac.read_home(file)? {
                    all.extend(npmrc(&text).map(|(n, v)| (camel(&n), v)));
                }
            }
            Settings(all)
        } else {
            mac.read_home(NEW)?.map_or_else(Settings::default, |t| yaml(&t))
        };
        Ok(Self { version, settings })
    }

    /// Whether the settings are in the older files.
    pub fn old(&self) -> bool {
        self.version.is_some_and(|v| v.0 <= 10)
    }
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    if !Pnpm::there(mac) {
        return Ok(Vec::new());
    }
    let pnpm = Pnpm::read(mac)?;
    let named = |settings: &Settings, names: &[&str]| -> Vec<Proxy> {
        names.iter().filter_map(|name| Proxy::new("pnpm", settings.get(name)?)).collect()
    };
    let mut found = named(&pnpm.settings, &["proxy", "httpProxy", "httpsProxy"]);
    // Version 11 still takes the proxies of npm's file. Without the version, the file of older ones counts too.
    let more = [(".npmrc", !pnpm.old()), (OLD, pnpm.version.is_none())];
    for (file, _) in more.into_iter().filter(|(_, read)| *read) {
        let own = Settings(mac.read_home(file)?.map_or_else(Vec::new, |t| npmrc(&t).collect()));
        found.extend(named(&own, &["proxy", "http-proxy", "https-proxy"]));
    }
    Ok(found)
}

/// `minimum-release-age` as `minimumReleaseAge`.
fn camel(name: &str) -> String {
    let mut parts = name.split('-');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, p| {
        let mut letters = p.chars();
        all + &letters.next().map(|c| c.to_ascii_uppercase().to_string()).unwrap_or_default() + letters.as_str()
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        State::{self, *},
        testing::Person,
    };

    const NEW: &str = "me/Library/Preferences/pnpm/config.yaml";
    const RC: &str = "me/Library/Preferences/pnpm/rc";

    fn check(version: &str, file: &str, text: &str, id: &str) -> (State, String) {
        let package = format!(r#"{{"name": "pnpm", "version": "{version}"}}"#);
        let mut files = vec![(file, text)];
        if version.is_empty() {
            files.push(("bin/pnpm", "a program of its own"));
        } else {
            files.extend([("bin/pnpm", "->../pnpm/bin/pnpm.cjs"), ("pnpm/bin/pnpm.cjs", ""), ("pnpm/package.json", &package)]);
        }
        Person::with(&files).check(id).unwrap()
    }

    #[test]
    fn finds_install_scripts_of_pnpm() {
        let id = "tools-pnpm-scripts";
        assert_eq!(check("12.30.1", NEW, "", id).0, Good);
        assert_eq!(check("12.30.1", NEW, "dangerouslyAllowAllBuilds: true\n", id).0, Bad);
        assert_eq!(check("", NEW, "dangerouslyAllowAllBuilds: true\n", id).0, Bad);
        assert_eq!(check("12.30.1", RC, "dangerously-allow-all-builds=true\n", id).0, Good, "no longer read");
        assert_eq!(check("10.34.0", RC, "dangerously-allow-all-builds=true\n", id).0, Bad);
        assert_eq!(check("10.34.0", "me/.npmrc", "dangerously-allow-all-builds=true\n", id).0, Bad);
        assert_eq!(check("9.15.9", RC, "", id).0, Weak);
        assert_eq!(check("9.15.9", RC, "ignore-scripts=true", id).0, Good);
    }

    #[test]
    fn the_file_of_npm_wins() {
        let package = r#"{"name": "pnpm", "version": "10.34.11"}"#;
        let files = [
            ("bin/pnpm", "->../pnpm/bin/pnpm.cjs"),
            ("pnpm/bin/pnpm.cjs", ""),
            ("pnpm/package.json", package),
            ("me/.npmrc", "minimum-release-age=0\n"),
            (RC, "minimum-release-age=10080\n"),
        ];
        assert_eq!(Person::with(&files).check("tools-pnpm-age").unwrap().0, Weak);
        let changed = crate::testing::fixed(&files, "tools-pnpm-age");
        assert_eq!(changed, [(".npmrc".to_owned(), String::new())]);
    }

    #[test]
    fn finds_how_long_pnpm_waits() {
        let id = "tools-pnpm-age";
        for (version, file, text, wanted) in [
            ("12.30.1", NEW, "", Weak),
            ("12.30.1", NEW, "minimumReleaseAge: 0\n", Weak),
            ("12.30.1", NEW, "minimumReleaseAge: 60\n", Weak),
            ("", NEW, "", Weak),
            ("", NEW, "minimumReleaseAge: 10080\n", Good),
            ("10.34.0", RC, "", Weak),
            ("10.34.0", RC, "minimum-release-age=10080\n", Good),
            ("10.15.0", RC, "minimum-release-age=10080\n", Weak),
            ("12.30.1", NEW, "minimumReleaseAge: soon\n", Unknown),
        ] {
            assert_eq!(check(version, file, text, id).0, wanted, "{version} {text}");
        }
    }
}

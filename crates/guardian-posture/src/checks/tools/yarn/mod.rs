//! The settings of Yarn. Version 1 and the later ones share little but the name.

pub mod age;
pub mod connection;
pub mod scripts;

use super::{package, proxy::Proxy};
use crate::Mac;
use guardian_format::{Settings, yaml, yaml_tree};
use std::io;

const FILE: &str = ".yarnrc.yml";
/// The file of version 1.
const CLASSIC: &str = ".yarnrc";

/// A setting of version 1: words, each of which can be in quotes. The last one counts.
fn classic_setting(text: &str, name: &str) -> Option<String> {
    let unquoted = |w: &str| w.trim_matches('"').to_owned();
    let mut lines = text.lines().filter_map(|l| l.trim().split_once([' ', '\t']));
    let (_, value) = lines.rfind(|(n, _)| unquoted(n).trim_start_matches("--install.") == name)?;
    Some(unquoted(value.trim()))
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    let mut found = Vec::new();
    if !Yarn::there(mac) && !mac.has(CLASSIC) {
        return Ok(found);
    }
    // Also those for single servers, which are nested.
    for (names, value) in yaml_tree(&mac.read_home(FILE)?.unwrap_or_default()) {
        if matches!(names.last(), Some(&("httpProxy" | "httpsProxy"))) {
            found.extend(Proxy::new("Yarn", value));
        }
    }
    if let Some(text) = mac.read_home(CLASSIC)? {
        found.extend(["proxy", "https-proxy"].iter().filter_map(|name| Proxy::new("Yarn", &classic_setting(&text, name)?)));
    }
    Ok(found)
}

pub struct Yarn {
    /// `None` if it could not be read, as with a program that starts the version a project asks for.
    pub version: Option<(u32, u32)>,
    /// Those of version 2 and later.
    pub settings: Settings,
}

impl Yarn {
    fn version(mac: &Mac) -> Option<(u32, u32)> {
        mac.program("yarn").and_then(|p| package::of(&p, "yarn")).map(|p| p.version)
    }

    pub fn there(mac: &Mac) -> bool {
        mac.has(FILE) || mac.program("yarn").is_some()
    }

    /// Whether there is a version with the current settings, as far as it can be told.
    pub fn current(mac: &Mac) -> bool {
        mac.has(FILE) || (Self::there(mac) && Self::version(mac).is_none_or(|v| v.0 > 1))
    }

    pub fn read(mac: &Mac) -> io::Result<Self> {
        let settings = mac.read_home(FILE)?.map_or_else(Settings::default, |t| yaml(&t));
        Ok(Self { version: Self::version(mac), settings })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        State::{self, *},
        testing::Person,
    };

    fn me(version: &str, files: &[(&str, &str)]) -> Person {
        let package = format!(r#"{{"name": "yarn", "version": "{version}"}}"#);
        let mut all = files.to_vec();
        if version.is_empty() {
            all.push(("bin/yarn", "a shim"));
        } else {
            all.extend([("bin/yarn", "->../yarn/bin/yarn.js"), ("yarn/bin/yarn.js", ""), ("yarn/package.json", &package)]);
        }
        Person::with(&all)
    }
    fn check(version: &str, text: &str, id: &str) -> (State, String) {
        me(version, &[("me/.yarnrc.yml", text)]).check(id).unwrap()
    }

    #[test]
    fn finds_install_scripts_of_yarn() {
        let id = "tools-yarn-scripts";
        for (version, text, wanted) in [
            ("4.19.0", "", Good),
            ("4.13.0", "", Weak),
            ("", "", Weak),
            ("", "enableScripts: false\n", Good),
            ("4.19.0", "enableScripts: true\n", Bad),
            ("1.22.22", "enableScripts: true\n", Bad),
        ] {
            assert_eq!(check(version, text, id).0, wanted, "{version} {text}");
        }
        assert_eq!(check("1.22.22", "enableScripts: false\n", id).0, Weak, "version 1 does not read that file");
        assert_eq!(me("1.22.22", &[]).check(id).unwrap().0, Weak);
        assert_eq!(me("1.22.22", &[("me/.yarnrc", "# x\nignore-scripts true\n")]).check(id).unwrap().0, Good);
    }

    #[test]
    fn finds_how_long_yarn_waits() {
        let id = "tools-yarn-age";
        for (version, text, wanted) in [
            ("4.19.0", "", Weak),
            ("4.14.0", "", Weak),
            ("", "", Weak),
            ("", "npmMinimalAgeGate: \"3d\"\n", Weak),
            ("", "npmMinimalAgeGate: \"1w\"\n", Good),
            ("", "npmMinimalAgeGate: 10080\n", Good),
            ("", "npmMinimalAgeGate: 2h\n", Weak),
            ("4.19.0", "npmMinimalAgeGate: 0\n", Weak),
            ("4.19.0", "npmMinimalAgeGate: soon\n", Unknown),
        ] {
            assert_eq!(check(version, text, id).0, wanted, "{version} {text}");
        }
        assert_eq!(me("1.22.22", &[]).check(id), None, "version 1 cannot wait");
    }
}

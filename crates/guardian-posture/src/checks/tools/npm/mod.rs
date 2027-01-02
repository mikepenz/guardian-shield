//! The settings of npm, put together the way npm does it.

pub mod age;
pub mod connection;
pub mod scripts;
pub mod sources;
pub mod version;

use super::{package, proxy::Proxy};
use crate::Mac;
use guardian_format::{Settings, npmrc};
use std::{io, path::PathBuf};

pub struct Npm {
    /// `None` if it could not be read.
    pub version: Option<(u32, u32)>,
    pub settings: Settings,
}

impl Npm {
    pub fn there(mac: &Mac) -> bool {
        mac.program("npm").is_some()
    }

    /// The file that comes with npm, then the global one, then the one of the person. Later ones win.
    pub fn read(mac: &Mac) -> io::Result<Self> {
        let package = mac.program("npm").and_then(|p| package::of(&p, "npm"));
        let pairs = |text: Option<String>| text.map_or_else(Vec::new, |t| npmrc(&t).collect());
        let builtin = match &package {
            Some(p) => pairs(crate::read(&p.folder.join("npmrc"))?),
            None => Vec::new(),
        };
        let user = pairs(mac.read_home(".npmrc")?);
        let mut own = Settings([builtin.clone(), user.clone()].concat());
        // Where the global file is can be set in the other two. Otherwise it belongs to the folder of Node.js.
        let named = |name: &str| {
            let value = own.get(name)?;
            value.strip_prefix("~/").and_then(|v| mac.home(v)).or_else(|| Some(PathBuf::from(value)).filter(|p| p.is_absolute()))
        };
        let global = match named("globalconfig").or_else(|| named("prefix").map(|p| p.join("etc/npmrc"))) {
            Some(file) => mac.read(file)?,
            None => match mac.program("node").as_deref().and_then(|node| node.parent()?.parent()) {
                Some(prefix) => crate::read(&prefix.join("etc/npmrc"))?,
                None => None,
            },
        };
        own.0 = [builtin, pairs(global), user].concat();
        Ok(Self { version: package.map(|p| p.version), settings: own })
    }
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    if !Npm::there(mac) {
        return Ok(Vec::new());
    }
    let settings = Npm::read(mac)?.settings;
    Ok(["https-proxy", "proxy"].iter().filter_map(|name| Proxy::new("npm", settings.get(name)?)).collect())
}

#[cfg(test)]
mod tests {
    use crate::{
        State::{self, *},
        testing::Person,
    };

    /// npm the way Homebrew and the installer of Node.js put it there.
    fn with(version: &str, user: &str, global: &str) -> Person {
        let package = format!(r#"{{"name": "npm", "version": "{version}"}}"#);
        Person::with(&[
            ("bin/npm", "->../lib/node_modules/npm/bin/npm-cli.js"),
            ("lib/node_modules/npm/bin/npm-cli.js", ""),
            ("lib/node_modules/npm/package.json", &package),
            ("bin/node", ""),
            ("etc/npmrc", global),
            ("me/.npmrc", user),
        ])
    }
    fn check(version: &str, user: &str, id: &str) -> (State, String) {
        with(version, user, "").check(id).unwrap()
    }

    #[test]
    fn reads_the_version_without_starting_npm() {
        let id = "tools-npm-version";
        assert_eq!(check("12.0.0", "", id).0, Good);
        let (state, text) = check("11.18.2", "", id);
        assert!(state == Weak && text.starts_with("npm 11 "), "{text}");
        assert_eq!(check("11.18.2", "ignore-scripts=true", id).0, Good);
        assert_eq!(Person::with(&[("bin/npm", "a shim")]).check(id).unwrap().0, Unknown);
        assert_eq!(Person::with(&[("me/.npmrc", "")]).check(id), None);
    }

    #[test]
    fn finds_install_scripts_that_are_all_allowed() {
        let id = "tools-npm-scripts";
        for (user, wanted) in [
            ("", Good),
            ("dangerously-allow-all-scripts=false", Good),
            ("dangerously-allow-all-scripts=true", Bad),
            ("dangerously-allow-all-scripts", Bad),
            ("; dangerously-allow-all-scripts=true", Good),
            ("dangerously-allow-all-scripts=true\nignore-scripts=true", Good),
            ("allow-scripts=esbuild", Good),
        ] {
            assert_eq!(check("12.1.0", user, id).0, wanted, "{user}");
        }
    }

    #[test]
    fn finds_how_long_npm_waits() {
        let id = "tools-npm-age";
        for (user, wanted) in [
            ("", Weak),
            ("min-release-age=0", Weak),
            ("min-release-age=null", Weak),
            ("min-release-age=0.5", Weak),
            ("min-release-age=3", Weak),
            ("min-release-age=7", Good),
        ] {
            assert_eq!(check("12.1.0", user, id).0, wanted, "{user}");
        }
        assert_eq!(check("12.1.0", "min-release-age=9", id).1, "npm takes a version only 9 days after it is published.");
        assert_eq!(check("12.1.0", "min-release-age=3", id).1, "npm waits only 3 days before it takes a new version, not 7 days.");
        let (state, text) = check("11.9.0", "min-release-age=3", id);
        assert!(state == Weak && text.contains("11.9 ignores"), "{text}");
    }

    #[test]
    fn finds_connections_without_protection() {
        let id = "tools-npm-connection";
        for (user, wanted) in [
            ("", Good),
            ("registry=https://a.test/", Good),
            ("registry=http://localhost:4873/", Good),
            ("strict-ssl=false", Bad),
            ("registry=http://a.test/", Bad),
            ("@me:registry=http://a.test/", Bad),
            ("//a.test/:_authToken=x", Good),
        ] {
            assert_eq!(check("12.1.0", user, id).0, wanted, "{user}");
        }
    }

    #[test]
    fn puts_the_files_together_like_npm() {
        let id = "tools-npm-connection";
        let found = |user: &str, global: &str| with("12.1.0", user, global).check(id).unwrap().0;
        assert_eq!(found("", "strict-ssl=false"), Bad);
        assert_eq!(found("strict-ssl=true", "strict-ssl=false"), Good, "the person wins");
        assert_eq!(found("prefix=~/own", "strict-ssl=false"), Good, "another global file");
        let me = Person::with(&[("bin/npm", ""), ("me/.npmrc", "globalconfig=/other"), ("other", "strict-ssl=false")]);
        assert_eq!(me.check(id).unwrap().0, Bad);
    }
}

//! Dependencies that name a Git repository or a web address instead of a version.

use super::Npm;
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
    unclear,
};
use std::io;

pub struct NpmSources;

/// A setting that limits one of these sources.
struct Source {
    name: &'static str,
    what: &'static str,
    /// The first version where it does that without breaking installs from the registry. `allow-remote` exists since
    /// 11.14, but only 11.15 leaves the files of the registry alone.
    since: (u32, u32),
}

const SOURCES: [Source; 2] = [
    Source { name: "allow-git", what: "Git repositories", since: (11, 9) },
    Source { name: "allow-remote", what: "web addresses", since: (11, 15) },
];

/// What one setting leaves open. `None` if that depends on the version, and it is not known.
fn open(npm: &Npm, source: &Source) -> Option<bool> {
    match npm.settings.get(source.name) {
        // `root` keeps what the project lists itself, `none` refuses that too.
        Some("root" | "none") => Some(false),
        Some("all") => Some(true),
        // npm drops a value that it does not know. Its own default is `none` since version 12.
        _ => npm.version.map(|(major, _)| major < 12),
    }
}

/// The sources that this version can limit, and what it says to each.
fn limits(npm: &Npm) -> impl Iterator<Item = (&'static Source, Option<bool>)> {
    SOURCES.iter().filter(|s| npm.version.is_none_or(|v| v >= s.since)).map(|s| (s, open(npm, s)))
}

impl Check for NpmSources {
    fn id(&self) -> &'static str {
        "tools-npm-sources"
    }
    fn title(&self) -> &'static str {
        "Dependencies from Git and URLs with npm"
    }
    fn why(&self) -> &'static str {
        "A dependency can name a Git repository or a web address instead of a version. Guardian Shield does not check what comes from there. A project can allow this again in its own .npmrc."
    }
    fn caveat(&self) -> &'static str {
        "What your own package.json names still installs. An install fails where another package names a Git repository or web address. With allow-remote, it can also fail where a dependency of a dependency is downloaded from somewhere else than your registry, as with some private registries and lockfiles made with another one."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Npm::there(mac) && Npm::read(mac).map_or(true, |npm| limits(&npm).next().is_some())
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let npm = Npm::read(mac)?;
        let open: Vec<_> = limits(&npm).filter(|(_, open)| *open == Some(true)).map(|(s, _)| s).collect();
        if !open.is_empty() {
            let what: Vec<_> = open.iter().map(|s| format!("{} ({})", s.what, s.name)).collect();
            let lines: Vec<_> = open.iter().map(|s| format!("{}=root", s.name)).collect();
            return Outcome::weak(
                format!("npm lets any package in a project bring code from {}.", what.join(" and ")),
                format!("Set {} in ~/.npmrc.", lines.join(" and ")),
            );
        }
        if limits(&npm).any(|(_, open)| open.is_none()) {
            return unclear("the version of npm");
        }
        match npm.version {
            Some((11, minor @ ..15)) => Outcome::good(format!(
                "npm takes no Git repository that only another package names. npm 11.{minor} cannot safely do the same for web addresses."
            )),
            _ => Outcome::good("npm takes nothing from a Git repository or web address that only another package names."),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        let Ok(npm) = Npm::read(mac) else { return Vec::new() };
        // Without the version there is no telling whether a setting would break installs.
        if npm.version.is_none() {
            return Vec::new();
        }
        // Only what is open, so nothing that is stricter already gets loosened.
        limits(&npm)
            .filter(|(_, open)| *open == Some(true))
            .map(|(s, _)| Edit { file: ".npmrc", form: Form::Npmrc, name: s.name, value: Some("root".into()) })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    fn with(version: &str, user: &str) -> Person {
        let package = format!(r#"{{"name": "npm", "version": "{version}"}}"#);
        Person::with(&[("bin/npm", "->../npm/bin/cli.js"), ("npm/bin/cli.js", ""), ("npm/package.json", &package), ("me/.npmrc", user)])
    }

    #[test]
    fn finds_what_dependencies_may_bring_from_git_and_urls() {
        let id = "tools-npm-sources";
        for (version, user, wanted) in [
            ("12.2.3", "", Some(Good)),
            ("12.2.3", "allow-git=all", Some(Weak)),
            ("12.2.3", "allow-remote=all", Some(Weak)),
            ("12.2.3", "allow-git=root\nallow-remote=none", Some(Good)),
            ("12.2.3", "allow-git=nonsense", Some(Good)),
            ("11.21.3", "", Some(Weak)),
            ("11.15.0", "allow-git=root", Some(Weak)),
            ("11.15.0", "allow-remote=root", Some(Weak)),
            ("11.15.0", "allow-git=root\nallow-remote=root", Some(Good)),
            ("11.15.0", "allow-git=none\nallow-remote=none", Some(Good)),
            ("11.14.0", "allow-git=root", Some(Good)),
            ("11.14.0", "allow-remote=root", Some(Weak)),
            ("11.9.0", "allow-git=none", Some(Good)),
            ("11.8.0", "", None),
            ("10.9.4", "allow-git=all", None),
        ] {
            assert_eq!(with(version, user).check(id).map(|(state, _)| state), wanted, "{version} {user}");
        }
        let text = with("11.14.0", "allow-git=root").check(id).unwrap().1;
        assert!(text.contains("11.14 cannot"), "{text}");
    }

    #[test]
    fn an_unknown_version_is_not_guessed() {
        let id = "tools-npm-sources";
        let check = |user: &str| Person::with(&[("bin/npm", "a shim"), ("me/.npmrc", user)]).check(id).unwrap().0;
        assert_eq!(check(""), Unknown);
        assert_eq!(check("allow-git=all"), Weak);
        assert_eq!(check("allow-git=root\nallow-remote=root"), Good);
        assert!(crate::testing::fixed(&[("bin/npm", "a shim"), ("me/.npmrc", "allow-git=all\n")], id).is_empty());
    }
}

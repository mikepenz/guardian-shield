//! Dependencies of dependencies that name a Git repository or a web address instead of a version.

use super::{NEW, OLD, Pnpm};
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
    unclear,
};
use std::io;

pub struct PnpmSources;

const NAME: &str = "blockExoticSubdeps";
const OLD_NAME: &str = "block-exotic-subdeps";
/// The first version where the setting does not break `pnpm add`.
const SINCE: (u32, u32) = (10, 27);

impl Check for PnpmSources {
    fn id(&self) -> &'static str {
        "tools-pnpm-sources"
    }
    fn title(&self) -> &'static str {
        "Dependencies from Git and URLs with pnpm"
    }
    fn why(&self) -> &'static str {
        "A dependency can name a Git repository or a web address instead of a version. Guardian Shield does not check what comes from there. A project can allow this again in its own settings."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Pnpm::there(mac) && Pnpm::read(mac).map_or(true, |p| p.version.is_none_or(|v| v >= SINCE))
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pnpm = Pnpm::read(mac)?;
        let good = || Outcome::good("pnpm takes nothing from a Git repository or web address that only another package names.");
        let fix = if pnpm.old() {
            "Set block-exotic-subdeps=true in ~/Library/Preferences/pnpm/rc, and remove another value of it from ~/.npmrc."
        } else {
            "Remove the line blockExoticSubdeps: false from ~/Library/Preferences/pnpm/config.yaml."
        };
        let weak = || {
            Outcome::weak(
                "pnpm lets any package in a project bring code from a Git repository or web address (blockExoticSubdeps).",
                format!(
                    "{fix} What your own package.json names still installs. An install fails where another package names such a source."
                ),
            )
        };
        match (pnpm.settings.get(NAME), pnpm.version) {
            (Some("true"), _) => good(),
            (Some("false"), _) => weak(),
            // Its own default since version 11.
            (_, Some((11.., _))) => good(),
            (_, Some(_)) => weak(),
            (_, None) => unclear("the version of pnpm"),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        let Ok(pnpm) = Pnpm::read(mac) else { return Vec::new() };
        // Older ones and unknown ones could break with the setting.
        if pnpm.version.is_none_or(|v| v < SINCE) {
            Vec::new()
        } else if pnpm.old() {
            // The file of npm wins over pnpm's own, so a line there has to go.
            vec![
                Edit { file: OLD, form: Form::Npmrc, name: OLD_NAME, value: Some("true".into()) },
                Edit { file: ".npmrc", form: Form::Npmrc, name: OLD_NAME, value: None },
            ]
        } else {
            vec![Edit { file: NEW, form: Form::Yaml, name: NAME, value: None }]
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    const NEW: &str = "me/Library/Preferences/pnpm/config.yaml";
    const RC: &str = "me/Library/Preferences/pnpm/rc";

    fn with<'a>(version: &str, files: &[(&'a str, &'a str)]) -> Person {
        let package = format!(r#"{{"name": "pnpm", "version": "{version}"}}"#);
        let mut all = vec![("bin/pnpm", "->../pnpm/bin/pnpm.cjs"), ("pnpm/bin/pnpm.cjs", ""), ("pnpm/package.json", &package)];
        all.extend_from_slice(files);
        Person::with(&all)
    }

    #[test]
    fn finds_what_dependencies_may_bring_from_git_and_urls() {
        let id = "tools-pnpm-sources";
        for (version, file, text, wanted) in [
            ("12.31.0", NEW, "", Some(Good)),
            ("12.31.0", NEW, "blockExoticSubdeps: false\n", Some(Weak)),
            ("11.0.0", NEW, "blockExoticSubdeps: true\n", Some(Good)),
            ("11.0.0", RC, "block-exotic-subdeps=false\n", Some(Good)),
            ("10.34.11", RC, "", Some(Weak)),
            ("10.34.11", RC, "block-exotic-subdeps=true\n", Some(Good)),
            ("10.34.11", "me/.npmrc", "block-exotic-subdeps=true\n", Some(Good)),
            ("10.26.0", RC, "", None),
            ("9.15.9", RC, "", None),
        ] {
            assert_eq!(with(version, &[(file, text)]).check(id).map(|(state, _)| state), wanted, "{version} {text}");
        }
        let shim = |text: &str| Person::with(&[("bin/pnpm", "a shim"), (NEW, text)]).check(id).unwrap().0;
        assert_eq!((shim(""), shim("blockExoticSubdeps: true\n"), shim("blockExoticSubdeps: false\n")), (Unknown, Good, Weak));
    }

    #[test]
    fn a_line_in_the_file_of_npm_goes_too() {
        let files = [
            ("bin/pnpm", "->../pnpm/bin/pnpm.cjs"),
            ("pnpm/bin/pnpm.cjs", ""),
            ("pnpm/package.json", r#"{"name": "pnpm", "version": "10.34.11"}"#),
            ("me/.npmrc", "a=b\nblock-exotic-subdeps=false\n"),
        ];
        let changed = crate::testing::fixed(&files, "tools-pnpm-sources");
        let wanted = [("Library/Preferences/pnpm/rc", "block-exotic-subdeps=true\n"), (".npmrc", "a=b\n")];
        assert_eq!(changed, wanted.map(|(file, text)| (file.to_owned(), text.to_owned())));
    }
}

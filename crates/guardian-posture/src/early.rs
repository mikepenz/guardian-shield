//! Commands for a version that a person allowed before its time. Guardian Shield lets it through then, but a tool with a
//! wait of its own still holds it back. Every tool knows its own way around that, for one version and nothing else.
//!
//! This takes nothing away from the protection: what nobody allowed is still refused by Guardian Shield.

use crate::{Mac, TOOLS};
use serde::Serialize;
use std::path::Path;

/// A version that may be used already.
pub struct Release<'a> {
    pub ecosystem: &'a str,
    pub package: &'a str,
    pub version: &'a str,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Early {
    pub tool: &'static str,
    /// The file of the project where `code` belongs. Without one it is a command.
    pub file: Option<&'static str>,
    pub code: String,
    /// What else a person should know. May be empty.
    pub note: &'static str,
}

impl Early {
    pub fn command(tool: &'static str, code: String, note: &'static str) -> Self {
        Self { tool, file: None, code, note }
    }
}

/// Names and versions come from the internet, and a person will run this. So nothing that means something to a shell or
/// that a tool would take for an option.
fn is_plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 200
        && !text.starts_with(['-', '~'])
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"@/._+-".contains(&b))
}

/// What to do in each tool that has a wait of its own. Only the one that asked, if that is known: `asked` is the chain of
/// programs, such as `zsh > npm`.
pub fn early(home: &Path, release: &Release, asked: &str) -> Vec<Early> {
    ways(&Mac::of(home, 0), release, asked)
}

fn ways(mac: &Mac, release: &Release, asked: &str) -> Vec<Early> {
    if !is_plain(release.package) || !is_plain(release.version) {
        return Vec::new();
    }
    let mut all: Vec<_> = TOOLS.checks.iter().filter(|c| c.applies(mac)).filter_map(|c| c.early(mac, release).ok()?).collect();
    let is_it = |e: &Early| asked.split([' ', '>']).any(|w| w.eq_ignore_ascii_case(e.tool));
    if all.iter().any(is_it) {
        all.retain(is_it);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Person;

    fn person() -> Person {
        Person::with(&[
            ("bin/npm", "->../npm/bin/cli.js"),
            ("npm/bin/cli.js", ""),
            ("npm/package.json", r#"{"name":"npm","version":"12.2.3"}"#),
            ("bin/pnpm", "->../pnpm/bin/cli.js"),
            ("pnpm/bin/cli.js", ""),
            ("pnpm/package.json", r#"{"name":"pnpm","version":"11.1.0"}"#),
            ("bin/yarn", "->../yarn/bin/cli.js"),
            ("yarn/bin/cli.js", ""),
            ("yarn/package.json", r#"{"name":"yarn","version":"4.14.0"}"#),
            ("bin/bun", ""),
            ("bin/cargo", ""),
            ("me/.npmrc", "min-release-age=7\n"),
            ("me/.bunfig.toml", "[install]\nminimumReleaseAge = 604800\n"),
            ("me/.cargo/config.toml", "[registry]\nglobal-min-publish-age = \"7 days\"\n"),
        ])
    }

    fn of(ecosystem: &str, package: &str, version: &str, asked: &str) -> Vec<(&'static str, String)> {
        ways(&person().mac(), &Release { ecosystem, package, version }, asked).into_iter().map(|e| (e.tool, e.code)).collect()
    }

    #[test]
    fn every_tool_that_waits_has_a_way() {
        let all = of("npm", "@a/b", "1.2.3", "");
        assert_eq!(
            all,
            [
                ("npm", "npm install @a/b@1.2.3 --min-release-age-exclude=@a/b".into()),
                ("pnpm", "minimumReleaseAgeExclude:\n  - '@a/b@1.2.3'".into()),
                ("Bun", "bun add @a/b@1.2.3 --minimum-release-age=0".into()),
            ],
            "this Yarn does not wait"
        );
        assert_eq!(of("npm", "b", "1.0.0", "Terminal > zsh > bun").len(), 1);
        assert_eq!(
            of("cargo", "itoa", "1.0.19", "cargo"),
            [("Cargo", "CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update itoa --precise 1.0.19".into())]
        );
        assert!(of("maven", "a:b", "1", "").is_empty() && of("pypi", "six", "1.17.0", "uv").is_empty());
    }

    #[test]
    fn nothing_strange_gets_into_a_command() {
        for bad in ["a;b", "a b", "$(x)", "`x`", "a\nb", "--global", "a'b", "a&b", "a|b", "", "~x", "a*"] {
            assert!(of("npm", bad, "1.0.0", "").is_empty() && of("cargo", "a", bad, "").is_empty(), "{bad}");
        }
    }
}

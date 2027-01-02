//! Sign-ins to package and container registries, one entry for each.

use super::{Entry, Rank};

const REPLACE: &str = "On the registry’s website, delete the tokens and make new ones with only the rights you need. Turn on two-factor sign-in for publishing.";
const MISUSE: &str = "Versions of your packages that you did not publish, and new owners or tokens.";

const fn registry(id: &'static str, title: &'static str, home: &'static [&'static str]) -> Entry {
    Entry::new(id, Rank::Publish, title, REPLACE, MISUSE).at(home)
}

pub const ALL: &[Entry] = &[
    registry("npm", "npm", &[".npmrc", ".yarnrc.yml", ".bunfig.toml"]),
    registry("pypi", "PyPI", &[".pypirc", "Library/Application Support/pypoetry/auth.toml"]),
    registry("cargo", "crates.io", &[".cargo/credentials.toml", ".cargo/credentials"]),
    registry("rubygems", "RubyGems", &[".gem/credentials", ".local/share/gem/credentials"]),
    registry("maven", "Maven and Gradle repositories", &[".m2/settings.xml", ".gradle/gradle.properties"]),
    registry("nuget", "NuGet", &[".nuget/NuGet/NuGet.Config"]),
    registry("composer", "Composer", &[".composer/auth.json", ".config/composer/auth.json"]),
    registry("pub", "pub.dev", &["Library/Application Support/dart/pub-credentials.json"]),
    registry("hex", "Hex", &[".hex/hex.config"]),
    registry("containers", "Container registries", &[".docker/config.json"]),
];

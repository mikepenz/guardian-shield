//! How the package managers of a person are set up. Reads their settings and starts none of them, since that would run
//! foreign code. Settings of projects and variables of a terminal are not looked at.
//!
//! Each tool reads its settings in a module of its own, and each check has a file. Texts name settings and servers, never
//! other content of a file, since those files can hold passwords and tokens.

mod bun;
mod cargo;
mod gradle;
mod maven;
mod npm;
mod package;
mod pip;
mod pnpm;
mod uv;
mod wait;
mod yarn;

use crate::Group;

pub const GROUP: Group = Group {
    id: "tools",
    checks: &[
        &npm::version::NpmVersion,
        &npm::scripts::NpmScripts,
        &npm::age::NpmAge,
        &npm::connection::NpmConnection,
        &pnpm::scripts::PnpmScripts,
        &pnpm::age::PnpmAge,
        &yarn::scripts::YarnScripts,
        &yarn::age::YarnAge,
        &bun::BunAge,
        &uv::UvAge,
        &pip::connection::PipConnection,
        &pip::index::PipIndex,
        &gradle::connection::GradleConnection,
        &gradle::verification::GradleVerification,
        &maven::MavenMirrors,
        &cargo::CargoAge,
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mac, look, testing::Person};

    #[test]
    fn looks_only_at_tools_that_are_there() {
        assert!(look(&Mac::this(), GROUP).is_empty(), "no home folder, no tools");
        assert!(look(&Person::with(&[]).mac(), GROUP).is_empty());
        let found = look(&Person::with(&[("bin/bun", "")]).mac(), GROUP);
        assert_eq!(found.iter().map(|f| f.id).collect::<Vec<_>>(), ["tools-bun-age"]);
    }

    #[test]
    fn never_repeats_what_could_be_a_password() {
        let me = Person::with(&[
            ("bin/npm", ""),
            ("bin/pip3", ""),
            ("bin/mvn", ""),
            ("bin/gradle", ""),
            ("bin/pnpm", ""),
            ("me/.npmrc", "registry=http://me:SECRET@npm.corp.test/SECRET/\n@a:registry=http://SECRET:pa/SECRET@h.test\n//h.test/:_authToken=SECRET\nmin-release-age=SECRET\n"),
            ("me/.config/pip/pip.conf", "[global]\ntrusted-host = SECRET@pypi.corp.test\nextra-index-url = https://SECRET:SECRET@pypi.corp.test/SECRET\n https://SECRET#@b.test/\nindex-url=https://SECRET@c.test\n"),
            ("me/.m2/settings.xml", "<settings><servers><server><password>SECRET</password></server></servers><mirrors><mirror><id>SECRET</id><url>http://SECRET:SECRET@mvn.corp.test/SECRET</url></mirror></mirrors></settings>"),
            ("me/.gradle/init.gradle", "maven { url 'http://SECRET@gradle.corp.test/SECRET'; allowInsecureProtocol = true; password 'SECRET' }"),
            ("me/.gradle/gradle.properties", "org.gradle.dependency.verification=SECRET\ntoken=SECRET\n"),
            ("me/.yarnrc.yml", "npmAuthToken: SECRET\nenableScripts: SECRET\nnpmMinimalAgeGate: SECRET\n"),
            ("me/.config/uv/uv.toml", "exclude-newer = \"SECRET\"\n"),
            ("me/.bunfig.toml", "[install]\nminimumReleaseAge = \"SECRET\"\n"),
            ("me/.cargo/config.toml", "[registry]\ntoken = \"SECRET\"\nglobal-min-publish-age = \"SECRET\"\n"),
            ("me/Library/Preferences/pnpm/config.yaml", "minimumReleaseAge: SECRET\n"),
        ]);
        let found = look(&me.mac(), GROUP);
        assert_eq!(found.len(), GROUP.checks.len(), "each of them has read something");
        let all = format!("{found:?}");
        assert!(!all.contains("SECRET"), "{all}");
        for server in ["npm.corp.test", "pypi.corp.test", "mvn.corp.test", "gradle.corp.test"] {
            assert!(all.contains(server), "{server}: {all}");
        }
    }
}

//! How the package managers of a person are set up. Reads their settings and starts none of them, since that would run
//! foreign code. Settings of projects and variables of a terminal are not looked at.
//!
//! Each tool reads its settings in a module of its own, and each check has a file. Texts name settings and servers, never
//! other content of a file, since those files can hold passwords and tokens.

mod bun;
mod cargo;
mod go;
mod gradle;
mod maven;
mod npm;
mod package;
mod pip;
mod pnpm;
mod proxy;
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
        &npm::sources::NpmSources,
        &npm::connection::NpmConnection,
        &pnpm::scripts::PnpmScripts,
        &pnpm::age::PnpmAge,
        &pnpm::sources::PnpmSources,
        &yarn::scripts::YarnScripts,
        &yarn::age::YarnAge,
        &yarn::connection::YarnConnection,
        &bun::BunAge,
        &uv::age::UvAge,
        &uv::connection::UvConnection,
        &pip::connection::PipConnection,
        &pip::index::PipIndex,
        &gradle::connection::GradleConnection,
        &gradle::verification::GradleVerification,
        &maven::MavenMirrors,
        &cargo::CargoAge,
        &go::GoSource,
        &proxy::Proxies,
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mac, look, testing::Person};

    #[test]
    fn looks_only_at_tools_that_are_there() {
        assert!(look(&Mac::this(), GROUP).is_empty(), "no home folder, no tools");
        // A proxy matters for whatever is downloaded, so it is looked for without any tool.
        let ids = |files: &[(&str, &str)]| look(&Person::with(files).mac(), GROUP).iter().map(|f| f.id).collect::<Vec<_>>();
        assert_eq!(ids(&[]), ["tools-proxy"]);
        assert_eq!(ids(&[("bin/bun", "")]), ["tools-bun-age", "tools-proxy"]);
    }

    #[test]
    fn never_repeats_what_could_be_a_password() {
        let me = Person::with(&[
            ("bin/npm", ""),
            ("bin/pip3", ""),
            ("bin/mvn", ""),
            ("bin/gradle", ""),
            ("bin/pnpm", ""),
            ("bin/go", ""),
            (
                "me/Library/Application Support/go/env",
                "GOPROXY=https://SECRET:SECRET@go.corp.test/SECRET|direct\nGOPRIVATE=SECRET.test\nGOFLAGS=SECRET\n",
            ),
            (
                "me/.npmrc",
                "registry=http://me:SECRET@npm.corp.test/SECRET/\n@a:registry=http://SECRET:pa/SECRET@h.test\n//h.test/:_authToken=SECRET\nmin-release-age=SECRET\nallow-git=SECRET\nallow-remote=SECRET\nhttps-proxy=http://SECRET:SECRET@proxy.corp.test:8/SECRET\n",
            ),
            (
                "me/.config/pip/pip.conf",
                "[global]\ntrusted-host = SECRET@pypi.corp.test\nextra-index-url = https://SECRET:SECRET@pypi.corp.test/SECRET\n https://SECRET#@b.test/\nindex-url=https://SECRET@c.test\n",
            ),
            (
                "me/.m2/settings.xml",
                "<settings><servers><server><password>SECRET</password></server></servers><mirrors><mirror><id>SECRET</id><url>http://SECRET:SECRET@mvn.corp.test/SECRET</url></mirror></mirrors></settings>",
            ),
            (
                "me/.gradle/init.gradle",
                "maven { url 'http://SECRET@gradle.corp.test/SECRET'; allowInsecureProtocol = true; password 'SECRET' }",
            ),
            ("me/.gradle/gradle.properties", "org.gradle.dependency.verification=SECRET\ntoken=SECRET\n"),
            ("me/.yarnrc.yml", "npmAuthToken: SECRET\nenableScripts: SECRET\nnpmMinimalAgeGate: SECRET\n"),
            (
                "me/.config/uv/uv.toml",
                "exclude-newer = \"SECRET\"\nhttps-proxy = \"http://SECRET@proxy.corp.test:8\"\nallow-insecure-host = [\"SECRET@uv.corp.test\"]\n",
            ),
            ("me/.bunfig.toml", "[install]\nminimumReleaseAge = \"SECRET\"\n"),
            ("me/.zshrc", "export HTTPS_PROXY=http://SECRET:SECRET@shell.corp.test SECRET\nexport TOKEN=SECRET\n"),
            ("me/.profile", "export ALL_PROXY=http://SECRET:pa/SECRET@h.test\n"),
            ("me/.gitconfig", "[http]\n\tproxy = http://SECRET:SECRET@git.corp.test:8\n"),
            ("me/.cargo/config.toml", "[registry]\ntoken = \"SECRET\"\nglobal-min-publish-age = \"SECRET\"\n"),
            ("me/Library/Preferences/pnpm/config.yaml", "minimumReleaseAge: SECRET\nblockExoticSubdeps: SECRET\n"),
        ]);
        let found = look(&me.mac(), GROUP);
        assert_eq!(found.len(), GROUP.checks.len(), "each of them has read something");
        let all = format!("{found:?}");
        assert!(!all.contains("SECRET"), "{all}");
        for server in [
            "npm.corp.test",
            "pypi.corp.test",
            "mvn.corp.test",
            "gradle.corp.test",
            "go.corp.test",
            "uv.corp.test",
            "proxy.corp.test",
            "shell.corp.test",
            "git.corp.test",
        ] {
            assert!(all.contains(server), "{server}: {all}");
        }
    }

    /// A tool that is an npm package.
    fn package<'a>(name: &str, json: &'a str) -> [(String, &'a str); 2] {
        [(format!("bin/{name}"), "->../pkg/bin/cli.js"), ("pkg/package.json".into(), json)]
    }

    #[test]
    fn a_fix_that_is_offered_works() {
        let npm = |v: &str| format!(r#"{{"name":"npm","version":"{v}"}}"#);
        let pnpm = |v: &str| format!(r#"{{"name":"pnpm","version":"{v}"}}"#);
        let yarn = |v: &str| format!(r#"{{"name":"yarn","version":"{v}"}}"#);
        let old = "Library/Preferences/pnpm/rc";
        let new = "Library/Preferences/pnpm/config.yaml";
        // Tool, its package, the check, a file before, and the same file after. Without it, no fix is offered.
        for (tool, json, id, file, before, after) in [
            ("npm", npm("12.2.3"), "tools-npm-age", ".npmrc", "//r/:_authToken=a\n", Some("//r/:_authToken=a\nmin-release-age=7\n")),
            ("npm", npm("11.2.0"), "tools-npm-age", ".npmrc", "", None),
            ("npm", npm("12.2.3"), "tools-npm-scripts", ".npmrc", "dangerously-allow-all-scripts=true\na=b\n", Some("a=b\n")),
            ("npm", npm("12.2.3"), "tools-npm-connection", ".npmrc", "strict-ssl=false\n", Some("")),
            ("npm", npm("12.2.3"), "tools-npm-connection", ".npmrc", "strict-ssl=false\nregistry=http://r.test\n", None),
            ("pnpm", pnpm("10.20.0"), "tools-pnpm-age", old, "", Some("minimum-release-age=10080\n")),
            ("pnpm", pnpm("10.2.0"), "tools-pnpm-age", old, "", None),
            ("pnpm", pnpm("11.1.0"), "tools-pnpm-age", new, "minimumReleaseAge: 5\n", Some("minimumReleaseAge: 10080\n")),
            ("pnpm", pnpm("11.1.0"), "tools-pnpm-scripts", new, "dangerouslyAllowAllBuilds: true\n", Some("")),
            ("pnpm", pnpm("10.1.0"), "tools-pnpm-scripts", old, "dangerously-allow-all-builds=true\n", Some("")),
            ("yarn", yarn("4.12.0"), "tools-yarn-age", ".yarnrc.yml", "", Some("npmMinimalAgeGate: 10080\n")),
            ("yarn", yarn("4.2.0"), "tools-yarn-age", ".yarnrc.yml", "", None),
            ("yarn", yarn("4.2.0"), "tools-yarn-scripts", ".yarnrc.yml", "enableScripts: true\n", Some("enableScripts: false\n")),
            ("yarn", yarn("4.12.0"), "tools-yarn-connection", ".yarnrc.yml", "enableStrictSsl: false\na: b\n", Some("a: b\n")),
            ("yarn", yarn("1.22.22"), "tools-yarn-connection", ".yarnrc", "strict-ssl false\n", Some("")),
            ("yarn", yarn("1.22.22"), "tools-yarn-scripts", ".yarnrc", "# mine\n", Some("# mine\nignore-scripts true\n")),
            ("npm", npm("12.2.3"), "tools-npm-sources", ".npmrc", "allow-git=all\n", Some("allow-git=root\n")),
            ("npm", npm("11.21.3"), "tools-npm-sources", ".npmrc", "", Some("allow-git=root\nallow-remote=root\n")),
            // What is stricter already stays.
            ("npm", npm("11.21.3"), "tools-npm-sources", ".npmrc", "allow-git=none\n", Some("allow-git=none\nallow-remote=root\n")),
            ("npm", npm("11.14.0"), "tools-npm-sources", ".npmrc", "", Some("allow-git=root\n")),
            ("npm", npm("11.8.0"), "tools-npm-sources", ".npmrc", "", None),
            ("pnpm", pnpm("10.27.0"), "tools-pnpm-sources", old, "", Some("block-exotic-subdeps=true\n")),
            ("pnpm", pnpm("10.20.0"), "tools-pnpm-sources", old, "", None),
            ("pnpm", pnpm("11.1.0"), "tools-pnpm-sources", new, "blockExoticSubdeps: false\n", Some("")),
            (
                "bun",
                String::new(),
                "tools-bun-age",
                ".bunfig.toml",
                "[install]\nexact = true\n",
                Some("[install]\nminimumReleaseAge = 604800\nexact = true\n"),
            ),
            (
                "cargo",
                String::new(),
                "tools-cargo-age",
                ".cargo/config.toml",
                "[net]\nretry = 2\n",
                Some("[net]\nretry = 2\n\n[registry]\nglobal-min-publish-age = \"7 days\"\n"),
            ),
            ("cargo", String::new(), "tools-cargo-age", ".cargo/config", "[registries.crates-io]\nmin-publish-age = \"0\"\n", None),
            (
                "cargo",
                String::new(),
                "tools-cargo-age",
                ".cargo/config.toml",
                "[registry]\nglobal-min-publish-age = \"8 days\"\n[resolver]\nincompatible-publish-age = \"allow\"\n",
                Some("[registry]\nglobal-min-publish-age = \"8 days\"\n[resolver]\n"),
            ),
            (
                "cargo",
                String::new(),
                "tools-cargo-age",
                ".cargo/config.toml",
                "[registry]\nglobal-min-publish-age = \"5 hours\"\n[resolver]\nincompatible-publish-age = \"allow\"\n",
                Some("[registry]\nglobal-min-publish-age = \"7 days\"\n[resolver]\n"),
            ),
            (
                "gradle",
                String::new(),
                "tools-gradle-verification",
                ".gradle/gradle.properties",
                "a=b\norg.gradle.dependency.verification=off\n",
                Some("a=b\n"),
            ),
        ] {
            let mut files = if json.is_empty() { vec![(format!("bin/{tool}"), "")] } else { package(tool, &json).to_vec() };
            if !json.is_empty() {
                files.push(("pkg/bin/cli.js".into(), ""));
            }
            if !before.is_empty() {
                files.push((format!("me/{file}"), before));
            }
            let files: Vec<_> = files.iter().map(|(f, t)| (f.as_str(), *t)).collect();
            let wanted: Vec<_> = after.map(|a| (file.to_owned(), a.to_owned())).into_iter().collect();
            assert_eq!(crate::testing::fixed(&files, id), wanted, "{id} {json} {before}");
        }
    }

    #[test]
    fn every_tool_gets_the_wait_that_the_person_chose() {
        let me = Person::with(&[
            ("bin/npm", "->../npm/bin/cli.js"),
            ("npm/bin/cli.js", ""),
            ("npm/package.json", r#"{"name":"npm","version":"12.2.3"}"#),
            ("bin/pnpm", "->../pnpm/bin/cli.js"),
            ("pnpm/bin/cli.js", ""),
            ("pnpm/package.json", r#"{"name":"pnpm","version":"11.1.0"}"#),
            ("bin/yarn", "->../yarn/bin/cli.js"),
            ("yarn/bin/cli.js", ""),
            ("yarn/package.json", r#"{"name":"yarn","version":"4.16.0"}"#),
            ("bin/bun", ""),
            ("bin/cargo", ""),
        ]);
        for (days, lines) in [
            (1, ["min-release-age=1", "", "", "minimumReleaseAge = 86400", "global-min-publish-age = \"1 day\""]),
            (
                14,
                [
                    "min-release-age=14",
                    "minimumReleaseAge: 20160",
                    "npmMinimalAgeGate: 20160",
                    "minimumReleaseAge = 1209600",
                    "global-min-publish-age = \"14 days\"",
                ],
            ),
        ] {
            let found = look(&Mac { wait: days, ..me.mac() }, GROUP);
            for (tool, line) in ["npm", "pnpm", "yarn", "bun", "cargo"].into_iter().zip(lines) {
                let f = found.iter().find(|f| f.id == format!("tools-{tool}-age")).unwrap();
                let added: Vec<_> = f.changes.iter().flat_map(|c| c.add.iter().map(String::as_str)).collect();
                assert_eq!(added.concat(), line, "{tool} {days}");
                assert!(f.outcome.fix.contains(line), "what is said is what is done: {}", f.outcome.fix);
            }
        }
    }
}

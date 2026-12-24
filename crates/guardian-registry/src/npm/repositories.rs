//! The registries that the settings files and lockfiles of npm, pnpm, Yarn and Bun name.

use super::import::LOCKFILES;
use crate::{Address, addresses, text};
use guardian_format::{npmrc, toml, unquote, yaml_tree};
use std::collections::HashSet;

pub(super) const SETTINGS: &[&str] = &[".npmrc", ".yarnrc", ".yarnrc.yml", "bunfig.toml", ".bunfig.toml", "pnpm-workspace.yaml"];
/// pnpm keeps its own files in `Library/Preferences`.
pub(super) const HOME: &[&str] = &[
    ".npmrc",
    ".yarnrc",
    ".yarnrc.yml",
    ".bunfig.toml",
    "Library/Preferences/pnpm/rc",
    "Library/Preferences/pnpm/config.yaml",
    "Library/Preferences/pnpm/auth.ini",
];

pub(super) fn repositories(file: &str, body: &[u8]) -> Vec<Address> {
    let text = std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    match file {
        // The last two are pnpm's.
        ".npmrc" | "rc" | "auth.ini" => addresses(npmrc(text).filter(|(n, _)| n == "registry" || n.ends_with(":registry")).map(|(_, v)| v)),
        ".yarnrc" => addresses(classic_yarn(text)),
        ".yarnrc.yml" => addresses(yarn(text)),
        "bunfig.toml" | ".bunfig.toml" => addresses(bun(text)),
        "pnpm-workspace.yaml" | "config.yaml" => addresses(pnpm(text)),
        _ if LOCKFILES.contains(&file) => locked(text),
        _ => Vec::new(),
    }
}

/// Lines of `name "value"`.
fn classic_yarn(text: &str) -> impl Iterator<Item = &str> {
    let pairs = text.lines().filter_map(|l| l.trim().split_once([' ', '\t']));
    pairs.map(|(n, v)| (unquote(n), unquote(v))).filter(|(n, _)| *n == "registry" || n.ends_with(":registry")).map(|(_, v)| v)
}

fn yarn(text: &str) -> impl Iterator<Item = &str> {
    let named = |name: &[&str]| matches!(name, ["npmRegistryServer"] | ["npmScopes", _, "npmRegistryServer"]);
    yaml_tree(text).into_iter().filter(move |(n, _)| named(n)).map(|(_, v)| v)
}

/// `registry` and those of `install.scopes`, each as a text or as a table with a `url`.
fn bun(text: &str) -> impl Iterator<Item = String> {
    let named = |name: &str| {
        let scope = name.starts_with("install.scopes.") && ![".token", ".username", ".password"].iter().any(|s| name.ends_with(s));
        scope || name == "install.registry" || name == "install.registry.url"
    };
    toml(text).0.into_iter().filter(move |(n, _)| named(n)).map(|(_, v)| v)
}

/// `registry`, `namedRegistries`, and `registries` in both of its forms: the address by scope, or the address as name.
fn pnpm(text: &str) -> Vec<&str> {
    let tree = yaml_tree(text);
    // The same list can hold registries of other package managers.
    let foreign: HashSet<&str> = tree
        .iter()
        .filter_map(|(name, value)| match name[..] {
            ["registries", address, "ecosystem"] if *value != "npm" => Some(address),
            _ => None,
        })
        .collect();
    tree.iter()
        .filter_map(|(name, value)| match name[..] {
            ["registry"] | ["namedRegistries", _] => Some(*value),
            ["registries", address] if value.is_empty() || value.starts_with('{') => (!foreign.contains(address)).then_some(address),
            ["registries", _] => Some(*value),
            _ => None,
        })
        .collect()
}

/// A lockfile names files, not registries. Where the address of a file has the usual shape, the registry is its start.
fn locked(text: &str) -> Vec<Address> {
    let plain = memchr::memmem::find_iter(text.as_bytes(), "http").filter_map(|at| {
        let rest = &text[at..];
        let url = &rest[..rest.find(|c: char| c.is_whitespace() || "\"'`,)]}<>#".contains(c)).unwrap_or(rest.len())];
        base(url)
    });
    // A lockfile has thousands of files from a few registries.
    let mut bases: HashSet<String> = plain.collect::<HashSet<_>>().into_iter().map(str::to_owned).collect();
    // Newer versions of Yarn keep an unusual address inside the name of the version, encoded.
    bases.extend(text.split("__archiveUrl=").skip(1).filter_map(|rest| {
        let url = text::percent_decode(&rest[..rest.find(['"', '&']).unwrap_or(rest.len())])?;
        base(&url).map(str::to_owned)
    }));
    addresses(bases)
}

/// The start of `<base>/<package>/-/<file>.tgz`. `None` for every other shape.
fn base(url: &str) -> Option<&str> {
    let url = url.split('?').next()?;
    let (front, file) = url.split_once("/-/")?;
    let (mut base, mut name) = front.rsplit_once('/')?;
    let mut scope = None;
    if let Some((s, n)) = name.split_once("%2f").or_else(|| name.split_once("%2F")) {
        (scope, name) = (Some(s), n);
    } else if let Some((before, s)) = base.rsplit_once('/').filter(|(_, s)| s.starts_with('@') || s.starts_with("%40")) {
        (scope, base) = (Some(s), before);
    }
    // Some servers repeat the scope in front of the file.
    let file = match file.rsplit_once('/') {
        Some((repeated, file)) => (Some(repeated) == scope).then_some(file)?,
        None => file,
    };
    let version = file.strip_suffix(".tgz")?.strip_prefix(name)?.strip_prefix('-')?;
    (!name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit())).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        repositories(file, body.as_bytes()).iter().map(Address::to_string).collect()
    }

    #[test]
    fn settings_of_each_tool() {
        for (file, body, expected) in [
            (
                ".npmrc",
                "; old\n# registry=https://no.test\nregistry=https://npm.corp.test/repository/all\n@a:registry = \"http://b.test:8081/npm/\"\n@c:registry=https://registry.npmjs.org/\n@d:registry=${REGISTRY}\n//npm.corp.test/:_authToken=x\nalways-auth=true\n",
                &["http://b.test:8081/npm/", "https://npm.corp.test/repository/all/", "https://registry.npmjs.org/"][..],
            ),
            ("rc", "registry=https://a.test", &["https://a.test/"]),
            ("auth.ini", "@a:registry=https://a.test\n//a.test/:_authToken=x", &["https://a.test/"]),
            (
                ".yarnrc",
                "# yarn lockfile v1\nregistry \"https://a.test/npm\"\n\"@s:registry\" \"https://b.test\"\nyarn-offline-mirror \"./mirror\"\ncafile \"https://no.test\"\n",
                &["https://a.test/npm/", "https://b.test/"],
            ),
            (
                ".yarnrc.yml",
                "nodeLinker: node-modules\nnpmRegistryServer: \"https://a.test\" # main\nnpmPublishRegistry: https://no.test\nnpmScopes:\n  my-company:\n    npmRegistryServer: 'https://b.test/api/npm/'\n    npmPublishRegistry: https://no.test\n    npmAuthToken: \"${TOKEN}\"\n  env:\n    npmRegistryServer: \"${REGISTRY:-https://no.test}\"\nnpmRegistries:\n  \"https://no.test\":\n    npmAlwaysAuth: true\n",
                &["https://a.test/", "https://b.test/api/npm/"],
            ),
            (
                "bunfig.toml",
                "[install]\nregistry = \"https://a.test\"\n[install.scopes]\nmyorg = \"https://b.test\"\n\"@my.org\" = { token = \"$TOKEN\", url = \"https://c.test/npm\" }\n[test]\nregistry = \"https://no.test\"\n",
                &["https://a.test/", "https://b.test/", "https://c.test/npm/"],
            ),
            (".bunfig.toml", "[install]\nregistry = { url = \"https://a.test\", token = \"x\" }\n", &["https://a.test/"]),
            ("bunfig.toml", "[install.registry]\nurl = \"https://a.test\"\npassword = \"https://no.test\"\n", &["https://a.test/"]),
            (
                "pnpm-workspace.yaml",
                "packages:\n  - apps/*\nregistry: https://a.test/\nregistries:\n  default: https://b.test/\n  \"@acme\": https://c.test/\nnamedRegistries:\n  work: https://d.test/\ncatalog:\n  x: https://no.test\n",
                &["https://a.test/", "https://b.test/", "https://c.test/", "https://d.test/"],
            ),
            (
                "config.yaml",
                "registries:\n  https://a.test/npm/:\n    serverType: artifactory\n    scopes: [\"@acme\"]\n  https://pypi.test/simple/:\n    ecosystem: pypi\n  https://b.test/:\n    ecosystem: npm\n",
                &["https://a.test/npm/", "https://b.test/"],
            ),
            ("package.json", "{\"publishConfig\":{\"registry\":\"https://no.test\"}}", &[]),
        ] {
            assert_eq!(found(file, body), expected, "{file} {body}");
        }
    }

    #[test]
    fn the_start_of_a_file_address() {
        for (url, expected) in [
            ("https://a.test/a/-/a-1.0.0.tgz", Some("https://a.test")),
            ("https://a.test/repository/npm-all/@s/n/-/n-2.0.0-rc.1.tgz", Some("https://a.test/repository/npm-all")),
            ("https://a.test/api/npm/virtual/@s/n/-/@s/n-1.0.0.tgz", Some("https://a.test/api/npm/virtual")),
            ("https://a.test/_packaging/feed@release/npm/@s%2fn/-/n-1.0.0.tgz", Some("https://a.test/_packaging/feed@release/npm")),
            ("https://a.test:8/x/a-b/-/a-b-1.0.0.tgz?sig=1", Some("https://a.test:8/x")),
            ("https://a.test/a/-/b-1.0.0.tgz", None),
            ("https://a.test/a/-/a-next.tgz", None),
            ("https://a.test/n/-/@s/n-1.0.0.tgz", None),
            ("https://a.test/download/@owner/n/1.0.0/abc123", None),
            ("https://a.test/a/-/a-1.0.0.zip", None),
        ] {
            assert_eq!(base(url), expected, "{url}");
        }
    }

    #[test]
    fn lockfiles_name_the_registries_their_files_came_from() {
        for (file, body, expected) in [
            (
                "package-lock.json",
                r#"{"packages":{"node_modules/a":{"resolved":"https://registry.npmjs.org/a/-/a-1.0.0.tgz","funding":{"url":"https://no.test/sponsor"}},
                    "node_modules/b":{"resolved":"https://npm.corp.test/repo/b/-/b-1.0.0.tgz"},
                    "node_modules/c":{"resolved":"git+https://github.com/a/c.git#abc"}}}"#,
                &["https://npm.corp.test/repo/", "https://registry.npmjs.org/"][..],
            ),
            ("npm-shrinkwrap.json", r#"{"dependencies":{"a":{"resolved":"http://a.test/a/-/a-1.0.0.tgz"}}}"#, &["http://a.test/"]),
            (
                "yarn.lock",
                "a@^1:\r\n  resolved \"https://a.test/a/-/a-1.0.0.tgz#0123\"\r\n\"b@npm:^1\":\r\n  resolution: \"b@npm:1.0.0::__archiveUrl=https%3A%2F%2Fb.test%2Fb%2F-%2Fb-1.0.0.tgz\"\r\n",
                &["https://a.test/", "https://b.test/"],
            ),
            (
                "pnpm-lock.yaml",
                "packages:\n  a@1.0.0:\n    resolution: {integrity: sha512-x, tarball: https://a.test/a/-/a-1.0.0.tgz}\n  b@1.0.0:\n    resolution:\n      tarball: https://b.test/n/b/-/b-1.0.0.tgz\n  c@1.0.0:\n    resolution: {tarball: https://codeload.github.com/a/c/tar.gz/abc}\n  no.test/d/1.0.0:\n    resolution: {integrity: sha512-x}\n",
                &["https://a.test/", "https://b.test/n/"],
            ),
            (
                "bun.lock",
                r#"{"packages":{"a":["a@1.0.0","https://a.test/a/-/a-1.0.0.tgz",{},"sha512-x"],"b":["b@1.0.0","",{},"sha512-x"]}}"#,
                &["https://a.test/"],
            ),
        ] {
            assert_eq!(found(file, body), expected, "{file}");
        }
    }
}

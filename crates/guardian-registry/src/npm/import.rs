//! What npm, pnpm, Yarn and Bun have on this Mac already: lockfiles and the download cache of npm.

use super::Npm;
use crate::{
    Cache, Ecosystem, Pin, Read, Request,
    json::{self, Entries, items},
    text,
};

pub(super) const LOCKFILES: &[&str] = &["package-lock.json", "npm-shrinkwrap.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock"];
pub(super) const CACHES: &[Cache] = &[Cache { folder: ".npm/_cacache/index-v5", depth: 2, read: Read::All }];

/// Yarn has its own name for the public registry.
const PUBLIC: &[&str] = &["registry.npmjs.org", "registry.yarnpkg.com"];

pub(super) fn locked(file: &str, body: &[u8]) -> Vec<Pin> {
    let mut pins = Vec::new();
    let lines = || std::str::from_utf8(body).unwrap_or_default();
    match file {
        "package-lock.json" | "npm-shrinkwrap.json" => package_lock(body, &mut pins),
        "yarn.lock" => yarn(lines(), &mut pins),
        "pnpm-lock.yaml" => pnpm(lines(), &mut pins),
        "bun.lock" => bun(body, &mut pins),
        _ => {}
    }
    pins.sort_unstable();
    pins.dedup();
    pins
}

/// An entry of the download cache. Each line is a hash, a tab and JSON, and the last whole one counts.
pub(super) fn cached(body: &[u8]) -> Option<Pin> {
    let (key, digest) = body.split(|b| *b == b'\n').rev().find_map(|line| {
        let entry = Entries::of(std::str::from_utf8(line).ok()?.split_once('\t')?.1)?;
        Some((json::string(entry.get("key")?)?, entry.get("integrity")))
    })?;
    // Removing an entry adds a line without a digest.
    if digest == Some("null") {
        return None;
    }
    // The key is a label followed by the address.
    tarball(&key[key.find("http")?..])
}

fn pin(name: &str, version: &str) -> Option<Pin> {
    let odd = |c: char| c.is_whitespace() || matches!(c, ':' | '\\' | '"' | '\'');
    // Only a scoped name has a slash.
    let shaped = !name.is_empty() && !name.contains(odd) && name.matches('/').count() == usize::from(name.starts_with('@'));
    (shaped && semver::Version::parse(version).is_ok()).then(|| Pin { package: Npm.normalize(name), version: version.into() })
}

/// The path of an address on the public registry.
fn public_path(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_at(rest.find('/')?);
    PUBLIC.contains(&host).then_some(path)
}

fn tarball(url: &str) -> Option<Pin> {
    match crate::classify(&Npm, Npm.hosts()[0], public_path(url)?) {
        Request::Artifact { package, version, .. } => pin(&package, &version),
        _ => None,
    }
}

fn package_lock(body: &[u8], pins: &mut Vec<Pin>) {
    let Some(doc) = Entries::parse(body) else { return };
    // Versions 2 and 3 list every folder. Version 2 repeats it all in the form of version 1.
    if let Some(packages) = doc.get("packages").and_then(Entries::of) {
        for (path, raw) in &packages.0 {
            // Without this folder it is the project itself or one of its workspaces.
            let Some((_, folder)) = path.rsplit_once("node_modules/") else { continue };
            let Some(entry) = Entries::of(raw).filter(|e| e.get("link") != Some("true")) else { continue };
            let field = |key| entry.get(key).and_then(json::string);
            pins.extend(match field("resolved") {
                Some(url) => tarball(&url),
                // An alias is installed under another name than its own.
                None => pin(field("name").as_deref().unwrap_or(folder), &field("version").unwrap_or_default()),
            });
        }
        return;
    }
    let mut todo: Vec<&str> = doc.get("dependencies").into_iter().collect();
    while let Some(raw) = todo.pop() {
        for (name, raw) in Entries::of(raw).map_or_else(Vec::new, |e| e.0) {
            let Some(entry) = Entries::of(raw) else { continue };
            todo.extend(entry.get("dependencies"));
            let field = |key| entry.get(key).and_then(json::string);
            pins.extend(match field("resolved") {
                Some(url) => tarball(&url),
                None => {
                    let version = field("version").unwrap_or_default();
                    match version.strip_prefix("npm:").and_then(|alias| alias.rsplit_once('@')) {
                        Some((real, version)) => pin(real, version),
                        None => pin(&name, &version),
                    }
                }
            });
        }
    }
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches(['"', '\''])
}

/// Both forms of `yarn.lock`: the classic one has `resolved` addresses, the newer one a `resolution` per entry.
fn yarn(lock: &str, pins: &mut Vec<Pin>) {
    for line in lock.lines() {
        // Without an address the classic form means a folder, so there is nothing else to read.
        if let Some(url) = line.strip_prefix("  resolved ") {
            pins.extend(tarball(unquote(url)));
        } else if let Some(resolution) = line.strip_prefix("  resolution: ") {
            pins.extend(berry(unquote(resolution)));
        }
    }
}

/// `name@npm:1.0.0`. Workspaces, patches, Git and folders have another protocol.
fn berry(resolution: &str) -> Option<Pin> {
    let (name, rest) = resolution.split_at(resolution.get(1..)?.find('@')? + 1);
    let rest = rest.strip_prefix("@npm:")?;
    let (version, params) = rest.split_once("::").unwrap_or((rest, ""));
    match params.split('&').find_map(|p| p.strip_prefix("__archiveUrl=")) {
        Some(url) => tarball(&text::percent_decode(url)?),
        None => pin(name, version),
    }
}

/// Only the `packages` section. From version 9 on, `snapshots` repeats it for every set of peers.
fn pnpm(lock: &str, pins: &mut Vec<Pin>) {
    let (mut in_packages, mut in_resolution) = (false, false);
    let mut entry: Option<Pin> = None;
    for line in lock.lines() {
        let field = line.trim_start_matches(' ');
        match line.len() - field.len() {
            _ if field.is_empty() => {}
            0 => {
                pins.extend(entry.take());
                in_packages = field == "packages:";
            }
            2 if in_packages => {
                pins.extend(entry.take());
                in_resolution = false;
                entry = field.strip_suffix(':').and_then(pnpm_key);
            }
            4 if in_packages => {
                in_resolution = field == "resolution:";
                let inline = field.strip_prefix("resolution: {").map(|f| f.trim_end_matches('}'));
                if inline.is_some_and(|f| f.split(", ").any(elsewhere)) {
                    entry = None;
                }
            }
            _ if in_resolution && elsewhere(field) => entry = None,
            _ => {}
        }
    }
    pins.extend(entry);
}

/// Whether a part of a `resolution` points away from the public registry.
fn elsewhere(part: &str) -> bool {
    match part.split_once(": ") {
        Some(("tarball", url)) => public_path(unquote(url)).is_none(),
        Some(("directory" | "repo", _)) => true,
        Some(("type", kind)) => kind == "git" || kind == "directory",
        _ => false,
    }
}

/// `name@1.0.0(peer@2.0.0)`, with `/` before it in version 6, or `/name/1.0.0_peer@2.0.0` in version 5.
fn pnpm_key(key: &str) -> Option<Pin> {
    let key = unquote(key);
    // Versions 5 and 6 put the host first when it is not the default one.
    let key = PUBLIC.iter().find_map(|h| key.strip_prefix(h).filter(|k| k.starts_with('/'))).unwrap_or(key);
    let (rooted, key) = key.strip_prefix('/').map_or((false, key), |k| (true, k));
    let scope = if key.starts_with('@') { key.find('/')? + 1 } else { 0 };
    let at = scope + key[scope..].find(['@', '/'])?;
    let (name, version) = (&key[..at], &key[at + 1..]);
    match key.as_bytes()[at] {
        b'@' => pin(name, version.split('(').next()?),
        _ if rooted => pin(name, version.split('_').next()?),
        _ => None,
    }
}

/// Bun writes JSON with a comma after the last item, which this blanks out.
fn without_trailing_commas(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let (mut in_string, mut escaped, mut comma) = (false, false, None);
    for &b in body {
        if in_string {
            in_string = escaped || b != b'"';
            escaped = !escaped && b == b'\\';
        } else {
            match b {
                b'}' | b']' => {
                    if let Some(at) = comma.take() {
                        out[at] = b' ';
                    }
                }
                b',' => comma = Some(out.len()),
                b' ' | b'\n' | b'\r' | b'\t' => {}
                _ => (comma, in_string) = (None, b == b'"'),
            }
        }
        out.push(b);
    }
    out
}

/// Every package is `["name@version", "registry", {..}, "digest"]`. The registry is empty for the default one.
fn bun(body: &[u8], pins: &mut Vec<Pin>) {
    let body = without_trailing_commas(body);
    let Some(packages) = Entries::parse(&body).and_then(|doc| Entries::of(doc.get("packages")?)) else { return };
    for (_, raw) in &packages.0 {
        let Some(parts) = items(raw) else { continue };
        let text = |i: usize| parts.get(i).and_then(|p| json::string(p));
        // Git and archive entries have an object in the place of the registry.
        if text(1).is_some_and(|registry| !registry.is_empty() && public_path(&registry).is_none()) {
            continue;
        }
        pins.extend(text(0).and_then(|id| {
            let (name, version) = id.rsplit_once('@')?;
            pin(name, version)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        Npm.locked(file, body.as_bytes()).into_iter().map(|p| format!("{} {}", p.package, p.version)).collect()
    }

    #[test]
    fn package_lock_with_folders() {
        let lock = r#"{"name":"demo","lockfileVersion":3,"packages":{
            "":{"name":"demo","version":"1.0.0"},
            "packages/tool":{"name":"@demo/tool","version":"0.1.0"},
            "node_modules/@demo/tool":{"resolved":"packages/tool","link":true},
            "node_modules/plain":{"version":"1.2.3","resolved":"https://registry.npmjs.org/plain/-/plain-1.2.3.tgz","integrity":"sha512-x"},
            "node_modules/plain/node_modules/@scope/inner":{"version":"2.0.0-rc.1","resolved":"https://registry.yarnpkg.com/@scope/inner/-/inner-2.0.0-rc.1.tgz"},
            "packages/tool/node_modules/no-address":{"version":"3.0.0"},
            "node_modules/nickname":{"name":"real-name","version":"4.0.0"},
            "node_modules/from-git":{"version":"1.0.0","resolved":"git+ssh://git@example.com/a/b.git#abc"},
            "node_modules/from-file":{"version":"1.0.0","resolved":"file:vendor/from-file.tgz"},
            "node_modules/from-mirror":{"version":"1.0.0","resolved":"https://npm.example.com/from-mirror/-/from-mirror-1.0.0.tgz"},
            "node_modules/twice":{"version":"1.2.3"},
            "node_modules/plain/node_modules/twice":{"version":"1.2.3"}}}"#;
        let expected = ["@scope/inner 2.0.0-rc.1", "no-address 3.0.0", "plain 1.2.3", "real-name 4.0.0", "twice 1.2.3"];
        assert_eq!(found("package-lock.json", lock), expected);
        assert_eq!(found("npm-shrinkwrap.json", lock), expected);
    }

    #[test]
    fn package_lock_with_nested_dependencies() {
        let lock = r#"{"lockfileVersion":1,"dependencies":{
            "plain":{"version":"1.2.3","resolved":"https://registry.npmjs.org/plain/-/plain-1.2.3.tgz","requires":{"inner":"^2"},
                "dependencies":{"inner":{"version":"2.0.0","bundled":true,"dependencies":{"@scope/deep":{"version":"3.0.0"}}}}},
            "nickname":{"version":"npm:@scope/real@4.0.0"},
            "from-git":{"version":"git+https://example.com/a.git#abc","from":"from-git@github:a/b"},
            "from-file":{"version":"file:../from-file"},
            "from-mirror":{"version":"1.0.0","resolved":"https://npm.example.com/from-mirror/-/from-mirror-1.0.0.tgz"}}}"#;
        assert_eq!(found("package-lock.json", lock), ["@scope/deep 3.0.0", "@scope/real 4.0.0", "inner 2.0.0", "plain 1.2.3"]);
    }

    #[test]
    fn classic_yarn() {
        let lock = r#"# yarn lockfile v1


"@scope/a@^1.0.0", "@scope/a@^1.1.0":
  version "1.1.0"
  resolved "https://registry.yarnpkg.com/@scope/a/-/a-1.1.0.tgz#0123"
  integrity sha512-x
  dependencies:
    resolved "^1.0.0"

nickname@npm:real@^2:
  version "2.0.0"
  resolved "https://registry.npmjs.org/real/-/real-2.0.0.tgz"

"from-git@git+https://example.com/a.git":
  version "1.0.0"
  resolved "git+https://example.com/a.git#abc"

"from-folder@file:./folder":
  version "1.0.0"

from-mirror@^1:
  version "1.0.0"
  resolved "https://npm.example.com/from-mirror/-/from-mirror-1.0.0.tgz"
"#;
        assert_eq!(found("yarn.lock", &lock.replace('\n', "\r\n")), ["@scope/a 1.1.0", "real 2.0.0"]);
    }

    #[test]
    fn newer_yarn() {
        let lock = r#"__metadata:
  version: 8

"@scope/a@npm:^1.0.0":
  version: 1.1.0
  resolution: "@scope/a@npm:1.1.0"
  dependencies:
    plain: "npm:^2.0.0"
  linkType: hard

"nickname@npm:real@^2":
  version: 2.0.0
  resolution: "real@npm:2.0.0"

"archive@npm:^3":
  resolution: "archive@npm:3.0.0::__archiveUrl=https%3A%2F%2Fregistry.npmjs.org%2Farchive%2F-%2Farchive-3.0.0.tgz"

"private@npm:^3":
  resolution: "private@npm:3.0.0::__archiveUrl=https%3A%2F%2Fnpm.example.com%2Fprivate%2F-%2Fprivate-3.0.0.tgz"

"demo@workspace:.":
  version: 0.0.0-use.local
  resolution: "demo@workspace:."

"patched@patch:patched@npm%3A1.0.0#~/fix.patch":
  resolution: "patched@patch:patched@npm%3A1.0.0#~/fix.patch::version=1.0.0&hash=abc"

"g@https://example.com/a.git":
  resolution: "g@https://example.com/a.git#commit=abc"

"l@portal:../l":
  resolution: "l@portal:../l::locator=demo%40workspace%3A."
"#;
        assert_eq!(found("yarn.lock", lock), ["@scope/a 1.1.0", "archive 3.0.0", "real 2.0.0"]);
    }

    #[test]
    fn pnpm_5() {
        let lock = "lockfileVersion: 5.4

dependencies:
  plain: 1.2.3

packages:

  /plain/1.2.3:
    resolution: {integrity: sha512-x}
    dev: false

  /@scope/a/1.0.0_@scope+peer@2.0.0:
    resolution: {integrity: sha512-x}

  /hashed/2.0.0_abc123:
    resolution: {integrity: sha512-x}

  registry.npmjs.org/named-host/3.0.0:
    resolution: {integrity: sha512-x}

  npm.example.com/private/1.0.0:
    resolution: {integrity: sha512-x}
    name: private
    version: 1.0.0

  github.com/someone/from-git/0123abc:
    resolution: {tarball: https://codeload.github.com/someone/from-git/tar.gz/0123abc}
    name: from-git
    version: 1.0.0

  file:projects/local.tgz:
    resolution: {integrity: sha512-x, tarball: file:projects/local.tgz}
";
        assert_eq!(found("pnpm-lock.yaml", lock), ["@scope/a 1.0.0", "hashed 2.0.0", "named-host 3.0.0", "plain 1.2.3"]);
    }

    #[test]
    fn pnpm_6() {
        let lock = "lockfileVersion: '6.0'

packages:

  /plain@1.2.3:
    resolution: {integrity: sha512-x}

  /@scope/a@1.0.0(@scope/peer@2.0.0)(other@1.0.0):
    resolution: {integrity: sha512-x}

  /public-address@2.0.0:
    resolution: {integrity: sha512-x, tarball: https://registry.npmjs.org/public-address/-/public-address-2.0.0.tgz}

  /private@1.0.0:
    resolution: {integrity: sha512-x, tarball: https://npm.example.com/private.tgz}

  npm.example.com/@scope/other@1.0.0:
    resolution: {integrity: sha512-x}
";
        assert_eq!(found("pnpm-lock.yaml", lock), ["@scope/a 1.0.0", "plain 1.2.3", "public-address 2.0.0"]);
    }

    #[test]
    fn pnpm_9() {
        let lock = "lockfileVersion: '9.0'

importers:

  .:
    dependencies:
      plain:
        specifier: ^1
        version: 1.2.3

packages:

  '@scope/a@1.0.0':
    resolution: {integrity: sha512-x}
    engines: {node: '>=18'}

  plain@1.2.3:
    resolution: {integrity: sha512-x}
    peerDependencies:
      peer: '*'

  block-form@1.0.0:
    resolution:
      tarball: https://npm.example.com/block-form.tgz

  from-git@https://codeload.github.com/someone/from-git/tar.gz/0123abc:
    resolution: {tarball: https://codeload.github.com/someone/from-git/tar.gz/0123abc}
    version: 1.0.0

  local@file:packages/local:
    resolution: {directory: packages/local, type: directory}

  cloned@1.0.0:
    resolution: {commit: abc, repo: https://example.com/a.git, type: git}

snapshots:

  only-a-snapshot@1.0.0: {}
";
        assert_eq!(found("pnpm-lock.yaml", lock), ["@scope/a 1.0.0", "plain 1.2.3"]);
    }

    #[test]
    fn bun_text_lock() {
        let lock = r#"{
  "lockfileVersion": 1,
  "workspaces": { "": { "name": "demo", }, },
  "packages": {
    "@scope/a": ["@scope/a@1.0.0", "", { "dependencies": { "plain": "^1" } }, "sha512-x"],
    "plain": ["plain@1.2.3", "https://registry.npmjs.org/plain/-/plain-1.2.3.tgz", {}, "sha512-x"],
    "x/nickname": ["real@2.0.0", "", {}, "a \" quote, ]"],
    "private": ["private@1.0.0", "https://npm.example.com/private.tgz", {}, "sha512-x"],
    "tool": ["tool@workspace:packages/tool"],
    "from-git": ["from-git@git+ssh://git@example.com/a.git#abc", {}, "abc"],
    "archive": ["archive@https://example.com/a.tgz", {}],
    "folder": ["folder@file:../folder", {}],
  },
}"#;
        assert_eq!(found("bun.lock", lock), ["@scope/a 1.0.0", "plain 1.2.3", "real 2.0.0"]);
    }

    #[test]
    fn download_cache() {
        let cache = &Npm.caches()[0];
        let read = |lines: &str| Npm.cached(cache, "ab/cd/ef", lines.as_bytes()).map(|p| (p.package, p.version));
        let line = |url: &str, digest: &str| {
            format!("\n0123\t{{\"key\":\"make-fetch-happen:request-cache:{url}\",\"integrity\":{digest},\"metadata\":{{}}}}")
        };
        let entry = line("https://registry.npmjs.org/@scope/a/-/a-1.0.0.tgz", "\"sha512-x\"");
        assert_eq!(read(&entry), Some(("@scope/a".into(), "1.0.0".into())));
        // A broken last line leaves the one before it.
        assert!(read(&format!("{entry}\n0123\t{{\"key\":")).is_some());
        assert_eq!(read(&(entry + &line("https://registry.npmjs.org/@scope/a/-/a-1.0.0.tgz", "null"))), None);
        assert_eq!(read(&line("https://registry.npmjs.org/plain", "\"sha512-x\"")), None);
        assert_eq!(read(&line("https://npm.example.com/a/-/a-1.0.0.tgz", "\"sha512-x\"")), None);
    }

    #[test]
    fn odd_input_finds_nothing() {
        for body in [
            "",
            "{\"packages\":{\"node_modules/a\":3}}",
            "packages:\n  '@:\n  /@a:\n  é:\n    resolution: {",
            "  resolved \"\n  resolution: é",
            "{\"packages\":{\"a\":[1,\"\\",
        ] {
            for file in LOCKFILES {
                assert!(found(file, body).is_empty(), "{file} {body}");
            }
        }
    }
}

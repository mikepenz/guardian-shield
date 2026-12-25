//! What pip, uv, Poetry, PDM and Pipenv have on this Mac already: lockfiles and the wheel cache of uv.
//! The cache of pip has hashed names, so it says nothing.

use super::PyPi;
use crate::{Cache, Ecosystem, Pin, Read};
use pep440_rs::Version;
use serde_json::Value;
use std::str::FromStr;

pub(super) const LOCKFILES: &[&str] = &["uv.lock", "poetry.lock", "pdm.lock", "Pipfile.lock", "requirements.txt"];

/// Only the folder for packages from PyPI. Those from other indexes are next to it.
const fn wheels(folder: &'static str) -> Cache {
    Cache { folder, depth: 1, read: Read::Nothing }
}

/// uv raises the number when the format changes and leaves the old folder. The names inside have stayed the same, so
/// some later numbers are listed too.
pub(super) const CACHES: &[Cache] = &[
    wheels(".cache/uv/wheels-v5/pypi"),
    wheels(".cache/uv/wheels-v6/pypi"),
    wheels(".cache/uv/wheels-v7/pypi"),
    wheels(".cache/uv/wheels-v8/pypi"),
    wheels(".cache/uv/wheels-v9/pypi"),
    wheels(".cache/uv/wheels-v10/pypi"),
    wheels(".cache/uv/wheels-v11/pypi"),
    wheels(".cache/uv/wheels-v12/pypi"),
];

pub(super) fn locked(file: &str, body: &[u8]) -> Vec<Pin> {
    let mut pins = Vec::new();
    let lines = || std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    match file {
        "uv.lock" | "poetry.lock" | "pdm.lock" => toml(lines(), &mut pins),
        "Pipfile.lock" => pipfile(body, &mut pins),
        "requirements.txt" => requirements(lines(), &mut pins),
        _ => {}
    }
    pins.sort_unstable();
    pins.dedup();
    pins
}

/// `name/1.0.0-py3-none-any.msgpack`. Each wheel also has a lock and a link to its content.
pub(super) fn cached(path: &str) -> Option<Pin> {
    let (name, file) = path.split_once('/')?;
    let tags = file.strip_suffix(".msgpack").or_else(|| file.strip_suffix(".http"))?;
    pin(name, tags.split('-').next()?)
}

fn pin(name: &str, version: &str) -> Option<Pin> {
    let named = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    // PyPI takes no local versions such as `1.0+cpu`, so those are from elsewhere.
    let versioned = !version.contains('+') && Version::from_str(version).is_ok();
    (named && versioned).then(|| Pin { package: PyPi.normalize(name), version: version.into() })
}

fn public(index: &str) -> bool {
    matches!(index.trim_end_matches('/'), "https://pypi.org/simple" | "https://pypi.python.org/simple")
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches(['"', '\''])
}

/// The `[[package]]` tables of uv, Poetry and PDM. Only `key = value` lines that are not indented matter.
fn toml(lock: &str, pins: &mut Vec<Pin>) {
    #[derive(Default)]
    struct Package<'a> {
        name: &'a str,
        version: &'a str,
        elsewhere: bool,
    }
    let finish = |p: Option<Package>| p.filter(|p| !p.elsewhere).and_then(|p| pin(p.name, p.version));
    let (mut package, mut table, mut in_text) = (None::<Package>, "", false);
    for line in lock.lines() {
        // A long text can have lines that look like tables or fields.
        let toggles = line.matches(r#"""""#).count() % 2 == 1;
        if in_text || toggles {
            in_text ^= toggles;
            continue;
        }
        if line.starts_with('[') {
            table = line;
            if line == "[[package]]" {
                pins.extend(finish(package.replace(Package::default())));
            }
            continue;
        }
        let (Some(p), Some((key, value))) = (&mut package, line.split_once(" = ")) else { continue };
        match (table, key) {
            ("[[package]]", "name") => p.name = unquote(value),
            ("[[package]]", "version") => p.version = unquote(value),
            // uv says for every package where it is from.
            ("[[package]]", "source") => {
                p.elsewhere = !value.strip_prefix("{ registry = \"").and_then(|v| v.split_once('"')).is_some_and(|(url, _)| public(url));
            }
            // PDM names another origin in the package itself.
            ("[[package]]", "git" | "hg" | "svn" | "bzr" | "path" | "url") => p.elsewhere = true,
            // Poetry has a table for it. `legacy` is its word for a package index.
            ("[package.source]", "type") => p.elsewhere |= unquote(value) != "legacy",
            ("[package.source]", "url") => p.elsewhere |= !public(unquote(value)),
            _ => {}
        }
    }
    pins.extend(finish(package));
}

fn pipfile(body: &[u8], pins: &mut Vec<Pin>) {
    let Ok(Value::Object(doc)) = serde_json::from_slice(body) else { return };
    let sources = doc.get("_meta").and_then(|m| m.get("sources")?.as_array()).map_or(&[][..], Vec::as_slice);
    // Without a name of an index, the first source counts.
    let from_pypi = |index: Option<&str>| {
        let source = index.map_or_else(|| sources.first(), |i| sources.iter().find(|s| s["name"] == i));
        source.map_or_else(|| index.is_none_or(|i| i == "pypi"), |s| s["url"].as_str().is_some_and(public))
    };
    for (_, packages) in doc.iter().filter(|(section, _)| *section != "_meta") {
        for (name, entry) in packages.as_object().into_iter().flatten() {
            if ["git", "hg", "svn", "bzr", "path", "file"].iter().any(|k| entry.get(k).is_some()) || !from_pypi(entry["index"].as_str()) {
                continue;
            }
            pins.extend(entry["version"].as_str().and_then(|v| pin(name, v.strip_prefix("==")?)));
        }
    }
}

/// Only lines of the form `name==version`. Ranges do not say which version was installed.
fn requirements(file: &str, pins: &mut Vec<Pin>) {
    for line in file.lines().map(str::trim) {
        if line.starts_with('-') {
            let index = line.strip_prefix("--index-url").or_else(|| line.strip_prefix("-i"));
            let index = index.map(|i| i.trim_start_matches([' ', '\t', '=']).split_whitespace().next().unwrap_or_default());
            // Another index takes the place of PyPI for the whole file.
            if line == "--no-index" || index.is_some_and(|i| !public(i)) {
                pins.clear();
                return;
            }
            continue;
        }
        // Cut off markers, comments, continuations and hashes.
        let wanted = line.split([';', '#', '\\']).next().and_then(|l| l.split(" --").next()).unwrap_or_default();
        let Some((name, version)) = wanted.split_once("==") else { continue };
        let name = name.split('[').next().unwrap_or_default();
        pins.extend(pin(name.trim(), version.trim()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        PyPi.locked(file, body.as_bytes()).into_iter().map(|p| format!("{} {}", p.package, p.version)).collect()
    }

    #[test]
    fn uv_lock() {
        let lock = r#"version = 1
requires-python = ">=3.12"

[[package]]
name = "My_Plain.pkg"
version = "1.2.3"
source = { registry = "https://pypi.org/simple" }
dependencies = [
    { name = "other" },
]
wheels = [
    { url = "https://files.pythonhosted.org/x.whl", hash = "sha256:00", size = 1 },
]

[package.metadata]
requires-dist = [{ name = "other" }]

[[package]]
name = "demo"
version = "0.1.0"
source = { editable = "." }

[[package]]
name = "from-git"
version = "1.0.0"
source = { git = "https://example.com/a.git#abc" }

[[package]]
name = "private"
version = "1.0.0"
source = { registry = "https://pypi.example.com/simple" }

[[package]]
name = "local"
version = "1.0.0"
source = { registry = "../wheels" }

[[package]]
name = "last"
version = "2.0.0rc1"
source = { registry = "https://pypi.org/simple/" }
"#;
        assert_eq!(found("uv.lock", lock), ["last 2.0.0rc1", "my-plain-pkg 1.2.3"]);
    }

    #[test]
    fn poetry_lock() {
        let lock = r#"[[package]]
name = "plain"
version = "1.0"
description = """
A long text
[[package]]
name = "inside-text"
version = "9.9"
"""
optional = false
files = [
    {file = "plain-1.0.tar.gz", hash = "sha256:00"},
]

[package.dependencies]
name = ">=1"
version = "*"

[[package]]
name = "explicit"
version = "2.0"

[package.source]
type = "legacy"
url = "https://pypi.org/simple"
reference = "public"

[[package]]
name = "private"
version = "1.0"

[package.source]
type = "legacy"
url = "https://pypi.example.com/simple"

[[package]]
name = "from-git"
version = "1.0"

[package.source]
type = "git"
url = "https://example.com/a.git"

[[package]]
name = "folder"
version = "1.0"

[package.source]
type = "directory"
url = "../folder"

[metadata]
lock-version = "2.0"
"#;
        assert_eq!(found("poetry.lock", lock), ["explicit 2.0", "plain 1.0"]);
    }

    #[test]
    fn pdm_lock() {
        let lock = r#"[metadata]
groups = ["default"]

[[package]]
name = "plain"
version = "1.0"
summary = "A package"
files = [
    {file = "plain-1.0.tar.gz", hash = "sha256:00"},
]

[[package]]
name = "plain"
version = "1.0"
extras = ["fast"]

[[package]]
name = "from-git"
version = "1.0"
git = "https://example.com/a.git"
revision = "abc"

[[package]]
name = "folder"
version = "1.0"
path = "./folder"

[[package]]
name = "archive"
version = "1.0"
url = "https://example.com/archive-1.0.tar.gz"
"#;
        assert_eq!(found("pdm.lock", lock), ["plain 1.0"]);
    }

    #[test]
    fn pipfile_lock() {
        let lock = r#"{"_meta":{"sources":[{"name":"pypi","url":"https://pypi.org/simple"},{"name":"own","url":"https://pypi.example.com/simple"}]},
            "default":{"Plain_Pkg":{"version":"==1.0","index":"pypi"},"no-index":{"version":"==2.0"},
                "private":{"version":"==1.0","index":"own"},"from-git":{"git":"https://example.com/a.git","ref":"abc"},
                "folder":{"path":".","editable":true},"ranged":{"version":">=1"}},
            "develop":{"tool":{"version":"==3.0"}}}"#;
        assert_eq!(found("Pipfile.lock", lock), ["no-index 2.0", "plain-pkg 1.0", "tool 3.0"]);
        let own = r#"{"_meta":{"sources":[{"name":"own","url":"https://pypi.example.com/simple"}]},"default":{"a":{"version":"==1.0"}}}"#;
        assert!(found("Pipfile.lock", own).is_empty());
    }

    #[test]
    fn requirements_file() {
        let file = "\u{feff}# comment\r
--extra-index-url https://pypi.example.com/simple\r
-r other.txt\r
-e ./folder\r
Plain_Pkg==1.0\r
extras[a,b] == 2.0 ; python_version < \"3.9\"  # why\r
hashed==3.0 \\\r
    --hash=sha256:00\r
one-line==4.0 --hash=sha256:00\r
ranged>=1.0\r
both>=1,==2.0\r
wildcard==1.*\r
arbitrary===1.0\r
local==1.0+cpu\r
direct @ https://example.com/direct-1.0.tar.gz\r
git+https://example.com/a.git#egg=from-git\r
./folder\r
";
        assert_eq!(found("requirements.txt", file), ["extras 2.0", "hashed 3.0", "one-line 4.0", "plain-pkg 1.0"]);
        for option in ["-i https://pypi.example.com/simple", "--index-url=https://pypi.example.com/simple", "--no-index"] {
            assert!(found("requirements.txt", &format!("a==1.0\n{option}\nb==1.0\n")).is_empty(), "{option}");
        }
        assert_eq!(found("requirements.txt", "--index-url https://pypi.org/simple/\na==1.0"), ["a 1.0"]);
    }

    #[test]
    fn wheel_cache() {
        let cache = &PyPi.caches()[0];
        let read = |path| PyPi.cached(cache, path, b"").map(|p| (p.package, p.version));
        assert_eq!(read("my-pkg/1.0.0-py3-none-any.msgpack"), Some(("my-pkg".into(), "1.0.0".into())));
        assert_eq!(read("my-pkg/2.0rc1-cp312-cp312-macosx_11_0_arm64.http"), Some(("my-pkg".into(), "2.0rc1".into())));
        for other in ["my-pkg/1.0.0-py3-none-any.lock", "my-pkg/1.0.0-py3-none-any", "my-pkg", "a/b/c.msgpack", "a/.msgpack"] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn odd_input_finds_nothing() {
        for body in [
            "",
            "[[package]]\nname = \"a\"\nsource = { registry = \"",
            "[[package]]\nversion = 1.0\n\"\"\"",
            "{\"default\":3,\"_meta\":[]}",
            "==\né==é\n[==1",
        ] {
            for file in LOCKFILES {
                assert!(found(file, body).is_empty(), "{file} {body}");
            }
        }
    }
}

//! What requirement files and `pyproject.toml` leave open. Only `==` with a whole version, or an address with a full
//! commit, pins. `requires-python` is meant for others.

use crate::{
    pins::{Open, archive_is_open, is_commit},
    toml::{self, Leaf, Value},
};

fn is_requirements(path: &str) -> bool {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let Some(stem) = name.strip_suffix(".txt") else { return false };
    stem.starts_with("requirements")
        || stem.starts_with("constraints")
        || stem.ends_with("-requirements")
        || stem.ends_with("_requirements")
        || folder.rsplit('/').next() == Some("requirements")
}

pub(super) fn declares(path: &str) -> bool {
    path.rsplit('/').next() == Some("pyproject.toml") || is_requirements(path)
}

pub(super) fn unpinned(path: &str, text: &str) -> Vec<Open> {
    if is_requirements(path) { requirements(text) } else { project(text) }
}

fn requirements(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    // A line that ends in `\` goes on, with the checksums for example.
    let mut joined = String::new();
    let mut first = 0;
    for (at, line) in text.lines().enumerate() {
        let line = if line.trim_start().starts_with('#') { "" } else { line.split(" #").next().unwrap_or_default() };
        if joined.is_empty() {
            first = at + 1;
        }
        if let Some(start) = line.trim_end().strip_suffix('\\') {
            joined.push_str(start);
            continue;
        }
        joined.push_str(line);
        let whole = std::mem::take(&mut joined);
        let mut line = whole.split(" --").next().unwrap_or_default().trim();
        if let Some(editable) = line.strip_prefix("-e ").or_else(|| line.strip_prefix("--editable ")) {
            line = editable.trim();
        }
        // Other options, and folders and files next to it.
        let word = line.split_whitespace().next().unwrap_or_default();
        if line.is_empty() || line.starts_with(['-', '.', '/']) || (word.contains('/') && !word.contains("://") && !word.contains('@')) {
            continue;
        }
        if word.contains("://") {
            if address_is_open(line) {
                let name = line.split_once("#egg=").map_or(word, |(_, egg)| egg);
                found.push(Open::new(first, name, word));
            }
        } else if let Some((name, spec)) = requirement(line) {
            found.push(Open::new(first, name, spec));
        }
    }
    found
}

/// The name and what is written after it, of a requirement that does not pin one version.
fn requirement(text: &str) -> Option<(&str, &str)> {
    let text = text.split(';').next().unwrap_or_default().trim();
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c))).unwrap_or(text.len());
    let (name, mut rest) = text.split_at(end);
    if name.is_empty() {
        return None;
    }
    rest = rest.trim_start();
    if rest.starts_with('[') {
        rest = rest.split_once(']').map_or("", |r| r.1).trim_start();
    }
    if let Some(address) = rest.strip_prefix('@') {
        let address = address.trim();
        return address_is_open(address).then_some((name, address));
    }
    let spec = rest.trim_matches(['(', ')']).trim();
    let exact =
        spec.strip_prefix("===").or_else(|| spec.strip_prefix("==")).is_some_and(|v| !v.contains([',', '*']) && !v.trim().is_empty());
    (!exact).then_some((name, if spec.is_empty() { "any version" } else { spec }))
}

fn address_is_open(address: &str) -> bool {
    if address.starts_with("file:") {
        return false;
    }
    let bare = address.split('#').next().unwrap_or_default().trim();
    if bare.starts_with("git+") || bare.starts_with("hg+") {
        return !bare.rsplit_once('@').is_some_and(|(_, reference)| is_commit(reference));
    }
    archive_is_open(bare).unwrap_or(true)
}

/// One spelling per name, as the registry does it.
fn same(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// One dependency written as a table: its path, and each field with its line and text.
struct Table(Vec<String>, Vec<(String, usize, String)>);

fn parts(leaf: &Leaf) -> Vec<&str> {
    leaf.path.iter().map(String::as_str).collect()
}

fn project(text: &str) -> Vec<Open> {
    let leaves = toml::leaves(text);
    let mut found = Vec::new();
    // What `uv` takes from elsewhere is named without a version in the list of dependencies.
    let elsewhere: Vec<String> = leaves
        .iter()
        .filter_map(|l| match parts(l)[..] {
            ["tool", "uv", "sources", name, "git" | "path" | "workspace" | "url"] => Some(same(name)),
            _ => None,
        })
        .collect();
    let mut tables: Vec<Table> = Vec::new();
    for leaf in &leaves {
        let path = parts(leaf);
        let list = matches!(
            path[..],
            ["project", "dependencies"]
                | ["project", "optional-dependencies", _]
                | ["dependency-groups", _]
                | ["build-system", "requires"]
                | ["tool", "uv", "dev-dependencies" | "override-dependencies" | "constraint-dependencies"]
                | ["tool", "pdm", "dev-dependencies", _]
        );
        if let (true, Value::List(items)) = (list, &leaf.value) {
            for (line, item) in items {
                if let Some((name, spec)) = requirement(item).filter(|(name, _)| !elsewhere.contains(&same(name))) {
                    found.push(Open::new(*line, name, spec));
                }
            }
        }
        // Tables with one entry per dependency, of Poetry and of the sources of `uv`.
        let at = match path[..] {
            ["tool", "poetry", "dependencies" | "dev-dependencies", ..] | ["tool", "uv", "sources", ..] => 3,
            ["tool", "poetry", "group", _, "dependencies", ..] => 5,
            _ => continue,
        };
        if leaf.path.len() <= at || leaf.path[at] == "python" {
            continue;
        }
        let key = leaf.path[..=at].to_vec();
        let field = leaf.path.get(at + 1).map_or("version", String::as_str).to_owned();
        let value = if let Value::Text(t) = &leaf.value { t.clone() } else { String::new() };
        match tables.iter_mut().find(|t| t.0 == key) {
            Some(table) => table.1.push((field, leaf.line, value)),
            None => tables.push(Table(key, vec![(field, leaf.line, value)])),
        }
    }
    for Table(key, fields) in tables {
        let field = |name: &str| fields.iter().find(|f| f.0 == name);
        let Some(name) = key.last() else { continue };
        if field("path").is_some() || field("workspace").is_some() || field("file").is_some() {
            continue;
        }
        if let Some((_, line, address)) = field("git") {
            match ["rev", "tag", "branch"].into_iter().find_map(|f| Some((f, field(f)?))) {
                Some(("rev", (_, _, commit))) if is_commit(commit) => {}
                Some((kind, (_, line, value))) => found.push(Open::new(*line, name, format!("git {kind} {value}"))),
                None => found.push(Open::new(*line, name, format!("git {address}"))),
            }
        } else if let Some((_, line, address)) = field("url") {
            if address_is_open(address) {
                found.push(Open::new(*line, name, address));
            }
        } else if let Some((_, line, version)) = field("version").filter(|_| key.get(1).is_some_and(|t| t == "poetry")) {
            let bare = version.trim().trim_start_matches('=').trim();
            if !(bare.starts_with(|c: char| c.is_ascii_digit()) && !bare.contains(['*', ',', '|', ' '])) {
                found.push(Open::new(*line, name, version));
            }
        }
    }
    found.sort_by_key(|o| o.line);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789012345678901234567890123456789";

    fn found(path: &str, text: &str) -> Vec<(usize, String, String)> {
        unpinned(path, text).into_iter().map(|o| (o.line, o.name, o.spec)).collect()
    }

    fn open(line: usize, name: &str, spec: &str) -> (usize, String, String) {
        (line, name.to_owned(), spec.to_owned())
    }

    #[test]
    fn knows_requirement_files() {
        for path in [
            "requirements.txt",
            "a/requirements-dev.txt",
            "constraints.txt",
            "requirements/base.txt",
            "test_requirements.txt",
            "pyproject.toml",
        ] {
            assert!(declares(path), "{path}");
        }
        assert!(!declares("notes.txt") && !declares("requirements.in"));
    }

    #[test]
    fn requirements_pin_with_two_equals_signs() {
        let text = format!(
            "# a comment\n--index-url https://example.org/simple\n-r other.txt\n-e .\n./vendor/x.whl\na==1.0.0\nb[x]==2.0 ; python_version > '3.9'\nc==3.0.0 \\\n  --hash=sha256:ab\nd>=1.0\ne\nf==1.*\ng~=2.0 # why\nh @ git+https://example.org/h@{SHA}\ni @ git+https://example.org/i@main\ngit+ssh://git@example.org/j.git#egg=j\nk==1,<2\n"
        );
        assert_eq!(
            found("requirements.txt", &text),
            [
                open(10, "d", ">=1.0"),
                open(11, "e", "any version"),
                open(12, "f", "==1.*"),
                open(13, "g", "~=2.0"),
                open(15, "i", "git+https://example.org/i@main"),
                open(16, "j", "git+ssh://git@example.org/j.git#egg=j"),
                open(17, "k", "==1,<2"),
            ]
        );
    }

    #[test]
    fn reads_the_lists_and_tables_of_a_project() {
        let text = format!(
            r#"[project]
requires-python = ">=3.10"
dependencies = [
  "a==1.0.0",
  "b>=1",
  "mine",
]

[dependency-groups]
dev = ["pytest", {{ include-group = "other" }}]

[build-system]
requires = ["hatchling==1.27.0"]

[tool.uv.sources]
mine = {{ workspace = true }}
c = {{ git = "https://example.org/c", branch = "main" }}

[tool.poetry.dependencies]
python = "^3.10"
d = "^2.0"
e = "1.2.3"
f = {{ git = "https://example.org/f", rev = "{SHA}" }}

[tool.poetry.group.test.dependencies]
g = {{ version = "*", optional = true }}
"#
        );
        assert_eq!(
            found("pyproject.toml", &text),
            [
                open(5, "b", ">=1"),
                open(10, "pytest", "any version"),
                open(17, "c", "git branch main"),
                open(21, "d", "^2.0"),
                open(26, "g", "*")
            ]
        );
    }
}

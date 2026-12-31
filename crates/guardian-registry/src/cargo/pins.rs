//! What a `Cargo.toml` leaves open. Cargo reads `1.2.3` as any later version that fits, so only `=1.2.3` pins.

use crate::{
    pins::{Open, is_commit, is_exact_semver},
    toml::{self, Value},
};

pub(super) fn declares(name: &str) -> bool {
    name == "Cargo.toml"
}

#[derive(Default)]
struct Dependency {
    path: Vec<String>,
    /// Each field with its line and text. A dependency written as a string only has `version`.
    fields: Vec<(String, usize, String)>,
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut all: Vec<Dependency> = Vec::new();
    for leaf in toml::leaves(text) {
        let tables = ["dependencies", "dev-dependencies", "build-dependencies"];
        let at = match leaf.path.first().map(String::as_str) {
            Some("package" | "workspace") if leaf.path.get(1).is_some_and(|p| p == "metadata") => continue,
            // `[patch.<registry>]` and `[replace]` take the place of dependencies.
            Some("patch") => Some(1),
            Some("replace") => Some(0),
            _ => leaf.path.iter().position(|p| tables.contains(&p.as_str())),
        };
        let Some(end) = at.map(|i| i + 2).filter(|&end| end <= leaf.path.len()) else { continue };
        let field = leaf.path.get(end).map_or("version", String::as_str).to_owned();
        let text = match leaf.value {
            Value::Text(text) => text,
            _ => String::new(),
        };
        let path = leaf.path[..end].to_vec();
        match all.iter_mut().find(|d| d.path == path) {
            Some(known) => known.fields.push((field, leaf.line, text)),
            None => all.push(Dependency { path, fields: vec![(field, leaf.line, text)] }),
        }
    }
    all.iter().filter_map(open).collect()
}

fn open(dependency: &Dependency) -> Option<Open> {
    let field = |name: &str| dependency.fields.iter().find(|f| f.0 == name);
    let name = dependency.path.last()?;
    // In the project itself, or written down once for the whole workspace.
    if field("path").is_some() || field("workspace").is_some() {
        return None;
    }
    if let Some((_, line, address)) = field("git") {
        let reference = ["rev", "tag", "branch"].into_iter().find_map(|f| Some((f, field(f)?)));
        return match reference {
            Some(("rev", (_, _, commit))) if is_commit(commit) => None,
            Some((kind, (_, line, value))) => Some(Open::new(*line, name, format!("git {kind} {value}"))),
            None => Some(Open::new(*line, name, format!("git {address}"))),
        };
    }
    let (_, line, version) = field("version")?;
    let exact = version.trim().strip_prefix('=').is_some_and(|v| is_exact_semver(v.trim()));
    (!exact).then(|| Open::new(*line, name, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_equals_sign_and_a_full_commit_pin() {
        let sha = "0123456789012345678901234567890123456789";
        let text = format!(
            r#"[package]
version = "1.0"
rust-version = "1.90"

[dependencies]
a = "1.2.3"
b = "=1.2.3"
c = {{ version = "=2.0.0", features = ["x"] }}
d.workspace = true
e = {{ path = "../e", version = "0.1" }}
f = {{ git = "https://example.org/f", rev = "{sha}" }}
g = {{ git = "https://example.org/g", tag = "v1" }}
h = {{ git = "https://example.org/h" }}

[dependencies.i]
features = ["y"]
version = "*"

[target.'cfg(unix)'.dev-dependencies]
j = "=1.0"

[workspace.dependencies]
k = {{ version = "0.4" }}

[patch.crates-io]
l = {{ git = "https://example.org/l", branch = "main" }}

[features]
dependencies = []
"#
        );
        let found: Vec<(usize, String, String)> = unpinned(&text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(
            found,
            [
                open(6, "a", "1.2.3"),
                open(12, "g", "git tag v1"),
                open(13, "h", "git https://example.org/h"),
                open(17, "i", "*"),
                open(20, "j", "=1.0"),
                open(23, "k", "0.4"),
                open(26, "l", "git branch main"),
            ]
        );
    }
}

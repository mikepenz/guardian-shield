//! What a `composer.json` leaves open. What the platform brings and what is stated for others stays as it is.

use crate::{
    json::{self, Entries},
    pins::{Open, is_commit, line_of},
};

pub(super) fn declares(name: &str) -> bool {
    name == "composer.json"
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    let Some(top) = Entries::of(text) else { return found };
    for section in ["require", "require-dev"] {
        let Some(entries) = top.get(section).and_then(Entries::of) else { continue };
        for (name, raw) in &entries.0 {
            // PHP itself and its extensions come with the system, not from a registry.
            if !name.contains('/') {
                continue;
            }
            if let Some(spec) = json::string(raw)
                && is_open(&spec)
            {
                found.push(Open::new(line_of(text, raw), name.as_ref(), spec));
            }
        }
    }
    found
}

fn is_open(spec: &str) -> bool {
    let spec = spec.split(" as ").next().unwrap_or_default().trim();
    if spec == "self.version" {
        return false;
    }
    // A branch is pinned by the commit after `#`.
    if let Some((_, reference)) = spec.split_once('#') {
        return !is_commit(reference);
    }
    let version = spec.split('@').next().unwrap_or_default().trim_start_matches(['=', 'v']).trim();
    let core = version.split('-').next().unwrap_or_default();
    !(core.split('.').count() >= 3 && core.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
        || version.contains([' ', ',', '|', '*'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_version_or_a_commit() {
        let text = r#"{
  "require": { "php": ">=8.1", "ext-json": "*", "a/a": "^1.0", "b/b": "1.2.3", "c/c": "dev-main",
    "d/d": "dev-main#0123456789012345678901234567890123456789", "e/e": "v2.0.0", "f/f": "1.0.*" },
  "require-dev": { "g/g": "~2.1" },
  "conflict": { "h/h": "<2" }
}"#;
        let found: Vec<(usize, String, String)> = unpinned(text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(found, [open(2, "a/a", "^1.0"), open(2, "c/c", "dev-main"), open(3, "f/f", "1.0.*"), open(4, "g/g", "~2.1")]);
    }
}

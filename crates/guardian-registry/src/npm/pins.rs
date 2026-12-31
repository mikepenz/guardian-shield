//! What a `package.json` leaves open. Ranges that are meant for others, `peerDependencies` and `engines`, stay as they are.

use crate::{
    json::{self, Entries},
    pins::{Open, archive_is_open, is_commit, is_exact_semver, latest_in, line_of},
};

pub(super) fn declares(name: &str) -> bool {
    name == "package.json"
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    let Some(top) = Entries::of(text) else { return found };
    let object = |of: &Entries<'_>, key: &str| of.get(key).map(str::to_owned);
    for section in ["dependencies", "devDependencies", "optionalDependencies", "catalog", "catalogs", "overrides", "resolutions"] {
        if let Some(entries) = top.get(section).and_then(Entries::of) {
            versions(text, &entries, "", 0, &mut found);
        }
    }
    // The overrides of pnpm have a place of their own.
    if let Some(pnpm) = top.get("pnpm").and_then(Entries::of)
        && object(&pnpm, "overrides").is_some()
        && let Some(entries) = pnpm.get("overrides").and_then(Entries::of)
    {
        versions(text, &entries, "", 0, &mut found);
    }
    if let Some(scripts) = top.get("scripts").and_then(Entries::of) {
        for (_, raw) in &scripts.0 {
            let Some(command) = json::string(raw) else { continue };
            let line = line_of(text, raw);
            found.extend(latest_in(&command).into_iter().map(|name| Open::new(line, name, "latest")));
        }
    }
    found
}

/// Names and versions, also in groups, as overrides and catalogs have them.
fn versions(text: &str, entries: &Entries<'_>, parent: &str, depth: usize, found: &mut Vec<Open>) {
    for (key, raw) in &entries.0 {
        // `.` in an override stands for the package around it.
        let name = if key == "." { parent } else { key };
        if let Some(spec) = json::string(raw) {
            if is_open(&spec) {
                found.push(Open::new(line_of(text, raw), name, spec));
            }
        } else if depth < 8
            && let Some(inner) = Entries::of(raw)
        {
            versions(text, &inner, name, depth + 1, found);
        }
    }
}

fn is_open(spec: &str) -> bool {
    let spec = spec.trim();
    // Folders and packages of the project itself, and names that stand for a version written elsewhere.
    let local = ["workspace:", "file:", "link:", "portal:", "catalog:", "patch:", "./", "../", "/", "~/", "$"];
    if local.iter().any(|p| spec.starts_with(p)) {
        return false;
    }
    if let Some(other) = spec.strip_prefix("npm:").or_else(|| spec.strip_prefix("jsr:")) {
        let version = other.rfind('@').filter(|&at| at > 0).map_or("", |at| &other[at + 1..]);
        // `jsr:1.2.3` names no other package.
        return !is_exact_semver(if version.is_empty() { other } else { version });
    }
    // An address, `github:owner/name` or just `owner/name`: a repository.
    if spec.contains(['/', ':']) && !spec.contains(' ') {
        if let Some((_, reference)) = spec.split_once('#') {
            return !is_commit(reference);
        }
        return archive_is_open(spec).unwrap_or(true);
    }
    !is_exact_semver(spec.trim_start_matches(['=', 'v']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_version_counts_as_pinned() {
        let sha = "0123456789012345678901234567890123456789";
        for spec in [
            "1.2.3",
            "=1.2.3",
            "v1.2.3-rc.1",
            "npm:other@1.2.3",
            "workspace:^",
            "file:../a",
            "link:./b",
            "catalog:",
            "$react",
            &format!("git+https://example.org/a.git#{sha}"),
            &format!("owner/name#{sha}"),
            "https://example.org/a-1.0.0.tgz",
        ] {
            assert!(!is_open(spec), "{spec}");
        }
        for spec in [
            "^1.2.3",
            "~1.2.3",
            "1.2",
            "1.x",
            "*",
            "",
            "latest",
            "next",
            ">=1.0.0",
            "1.0.0 - 2.0.0",
            "1.2.3 || 2.0.0",
            "npm:other@^1",
            "npm:other",
            "owner/name",
            "github:owner/name#main",
            "git+https://example.org/a.git#v1.0.0",
            "git@example.org:a/b.git#semver:^1",
            "https://github.com/a/b/archive/refs/heads/main.tar.gz",
        ] {
            assert!(is_open(spec), "{spec}");
        }
    }

    #[test]
    fn reads_every_section_but_those_meant_for_others() {
        let text = r#"{
  "version": "^0",
  "dependencies": { "a": "^1.0.0", "b": "2.0.0" },
  "devDependencies": {
    "c": "latest"
  },
  "peerDependencies": { "react": ">=18" },
  "engines": { "node": ">=20" },
  "overrides": { "d": { ".": "1.x", "e": "1.0.0" } },
  "pnpm": { "overrides": { "f": "~2" } },
  "scripts": { "gen": "npx tool@latest generate", "ok": "tool build" }
}"#;
        let found: Vec<(usize, String, String)> = unpinned(text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(
            found,
            [open(3, "a", "^1.0.0"), open(5, "c", "latest"), open(9, "d", "1.x"), open(10, "f", "~2"), open(11, "tool", "latest")]
        );
    }
}

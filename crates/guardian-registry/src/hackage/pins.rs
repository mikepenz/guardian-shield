//! What `stack.yaml` and `cabal.project` leave open: Git repositories without a full commit. The ranges of packages are
//! stated for others, and a resolver or a freeze file pins what is used.

use crate::{
    pins::{Open, is_commit},
    yaml::{self, Line},
};

pub(super) fn declares(name: &str) -> bool {
    matches!(name, "stack.yaml" | "cabal.project")
}

pub(super) fn unpinned(path: &str, text: &str) -> Vec<Open> {
    let cabal = path.ends_with(".project");
    let commit = if cabal { "tag" } else { "commit" };
    let mut found = Vec::new();
    // The lines that belong to one repository.
    let mut entry: Vec<Line<'_>> = Vec::new();
    for line in yaml::lines(text) {
        if line.item || line.indent == 0 {
            found.extend(open(&entry, commit));
            entry.clear();
        }
        entry.push(line);
    }
    found.extend(open(&entry, commit));
    found
}

fn open(entry: &[Line<'_>], commit: &str) -> Option<Open> {
    let get = |key: &str| entry.iter().find(|l| l.key == key);
    let location = get("git").or_else(|| get("github")).or_else(|| get("location"))?;
    match get(commit) {
        Some(c) if is_commit(c.value) => None,
        Some(c) => Some(Open::new(c.number, location.value, format!("git {commit} {}", c.value))),
        None => Some(Open::new(location.number, location.value, "git default branch")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositories_need_a_commit() {
        let sha = "0123456789012345678901234567890123456789";
        let found = |path: &str, text: &str| unpinned(path, text).into_iter().map(|o| (o.line, o.name, o.spec)).collect::<Vec<_>>();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        let stack = format!(
            "resolver: lts-22.0\nextra-deps:\n- acme-1.0.0\n- git: https://example.org/a\n  commit: abc\n- github: o/b\n  commit: {sha}\n"
        );
        assert_eq!(found("stack.yaml", &stack), [open(5, "https://example.org/a", "git commit abc")]);
        let cabal = format!(
            "packages: .\n\nsource-repository-package\n  type: git\n  location: https://example.org/c\n  tag: v1\n\nsource-repository-package\n  type: git\n  location: https://example.org/d\n  tag: {sha}\n"
        );
        assert_eq!(found("cabal.project", &cabal), [open(6, "https://example.org/c", "git tag v1")]);
    }
}

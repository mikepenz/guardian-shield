//! What a `pubspec.yaml` leaves open. A version on its own is exactly that one here. The Dart and Flutter needed are
//! meant for others.

use crate::{
    pins::{Open, is_commit, is_exact_semver},
    yaml::{self, Line},
};

pub(super) fn declares(name: &str) -> bool {
    matches!(name, "pubspec.yaml" | "pubspec_overrides.yaml")
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    let mut section = false;
    // One dependency: its line, and those below it.
    let mut entry: Vec<Line<'_>> = Vec::new();
    for line in yaml::lines(text) {
        let next = entry.first().is_none_or(|first| line.indent <= first.indent);
        if next {
            found.extend(open(&entry));
            entry.clear();
        }
        if line.indent == 0 {
            section = matches!(line.key, "dependencies" | "dev_dependencies" | "dependency_overrides");
        } else if section {
            entry.push(line);
        }
    }
    found.extend(open(&entry));
    found
}

fn open(entry: &[Line<'_>]) -> Option<Open> {
    let first = entry.first()?;
    let below = |key: &str| entry[1..].iter().find(|l| l.key == key);
    // `{ path: ../a }` on the same line.
    let inline = first.value.starts_with('{');
    if below("path").is_some() || below("sdk").is_some() || (inline && (first.value.contains("path:") || first.value.contains("sdk:"))) {
        return None;
    }
    if let Some(git) = below("git") {
        return match below("ref") {
            Some(r) if is_commit(r.value) => None,
            Some(r) => Some(Open::new(r.number, first.key, format!("git ref {}", r.value))),
            None => Some(Open::new(git.number, first.key, "git default branch")),
        };
    }
    let version = below("version").map_or(*first, |v| *v);
    let spec = version.value;
    (!is_exact_semver(spec)).then(|| {
        Open::new(
            version.number,
            first.key,
            if spec.is_empty() || (below("version").is_none() && entry.len() > 1) { "any version" } else { spec },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_version_or_a_commit() {
        let text = r#"name: x
environment:
  sdk: ">=3.0.0 <4.0.0"
dependencies:
  a: ^1.0.0
  b: 1.2.3
  c:
  d: any
  flutter:
    sdk: flutter
  e:
    path: ../e
  f:
    git:
      url: https://example.org/f.git
      ref: main
  g:
    git: https://example.org/g.git
  h:
    git:
      url: https://example.org/h.git
      ref: 0123456789012345678901234567890123456789
  i:
    hosted: https://example.org
    version: "^2.0.0" # why
dev_dependencies:
  j: '>=1.0.0 <2.0.0'
flutter:
  uses-material-design: true
"#;
        let found: Vec<(usize, String, String)> = unpinned(text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(
            found,
            [
                open(5, "a", "^1.0.0"),
                open(7, "c", "any version"),
                open(8, "d", "any"),
                open(16, "f", "git ref main"),
                open(18, "g", "git default branch"),
                open(25, "i", "^2.0.0"),
                open(27, "j", ">=1.0.0 <2.0.0"),
            ]
        );
    }
}

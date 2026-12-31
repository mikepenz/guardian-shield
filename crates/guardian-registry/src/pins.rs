//! Definitions that do not pin one version, so that they can stand for other code tomorrow than today. Each ecosystem
//! tells which of its own files state versions and what in them is open. Here is only what they share.

/// One definition that does not pin one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// Counted from 1.
    pub line: usize,
    pub name: String,
    /// As it is written, so a person knows what to change.
    pub spec: String,
}

impl Open {
    pub fn new(line: usize, name: impl Into<String>, spec: impl Into<String>) -> Self {
        Self { line, name: name.into(), spec: spec.into() }
    }
}

/// The full hash of a commit, which nobody can move.
pub fn is_commit(reference: &str) -> bool {
    matches!(reference.len(), 40 | 64) && reference.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `1.2.3`, with an optional preview and build part. `1.2` stands for more than one version where this counts.
pub fn is_exact_semver(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    core.split('.').count() == 3
        && core.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
}

/// An address of a file to download, rather than of a repository. It is open when it follows a branch or the latest.
pub fn archive_is_open(address: &str) -> Option<bool> {
    let path = address.split(['?', '#']).next().unwrap_or_default();
    [".tgz", ".tar.gz", ".tar.bz2", ".tar.xz", ".zip", ".whl", ".gem", ".jar"]
        .iter()
        .any(|e| path.ends_with(e))
        .then(|| path.contains("/heads/") || path.contains("/latest"))
}

/// The names that a line of a command asks for with `@latest`, whatever the tool.
pub fn latest_in(line: &str) -> Vec<&str> {
    const TAG: &str = "@latest";
    let named = |c: char| c.is_alphanumeric() || "-_./@${}".contains(c);
    line.match_indices(TAG)
        .filter_map(|(at, _)| {
            let after = line[at + TAG.len()..].chars().next();
            if after.is_some_and(|c| c.is_alphanumeric() || "-_/".contains(c)) {
                return None;
            }
            let before = &line[..at];
            let name = &before[before.rfind(|c| !named(c)).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8))..];
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// The line that a part of `text` starts on.
pub fn line_of(text: &str, part: &str) -> usize {
    let at = (part.as_ptr() as usize).saturating_sub(text.as_ptr() as usize).min(text.len());
    1 + memchr::memchr_iter(b'\n', &text.as_bytes()[..at]).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_latest_only_where_a_command_asks_for_it() {
        assert_eq!(
            latest_in("npx foo@latest && go install example.org/x/y@latest; npm i \"@a/b@latest\""),
            ["foo", "example.org/x/y", "@a/b"]
        );
        assert_eq!(latest_in("pnpm dlx ${TOOL}@latest"), ["${TOOL}"]);
        assert!(latest_in("mail bob@latest-news.example, x@latestish, or @latest alone").is_empty());
    }

    #[test]
    fn tells_one_version_from_many() {
        assert!(["1.2.3", "0.0.0-rc.1", "1.2.3+build.5"].iter().all(|v| is_exact_semver(v)));
        assert!(!["1", "1.2", "1.x", "1.2.*", "^1.2.3", "1.2.3 || 2.0.0", "latest", ""].iter().any(|v| is_exact_semver(v)));
    }
}

//! What a `Package.swift` leaves open. Only `exact` and the full hash of a commit pin.

use crate::pins::{Open, is_commit, line_of};

pub(super) fn declares(name: &str) -> bool {
    name == "Package.swift" || (name.starts_with("Package@swift-") && name.ends_with(".swift"))
}

/// The same text, with what is commented out made blank, so that every place stays where it is.
fn without_comments(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    let (mut at, mut string) = (0, false);
    while at < out.len() {
        let rest = &out[at..];
        if string {
            string = rest[0] != b'"' && rest[0] != b'\n';
            at += if rest[0] == b'\\' { 2 } else { 1 };
            continue;
        }
        let end = if rest.starts_with(b"//") {
            rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len())
        } else if rest.starts_with(b"/*") {
            rest.windows(2).position(|w| w == b"*/").map_or(rest.len(), |i| i + 2)
        } else {
            string = rest[0] == b'"';
            at += 1;
            continue;
        };
        out[at..at + end].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
        at += end;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Up to the bracket that closes the call.
fn inside(text: &str) -> &str {
    let (mut depth, mut string) = (0, false);
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'"' => string = !string,
            _ if string => {}
            b'(' | b'[' => depth += 1,
            b')' | b']' if depth == 0 => return &text[..at],
            b')' | b']' => depth -= 1,
            _ => {}
        }
    }
    text
}

/// The first string after a label, if one comes right after it.
fn after<'a>(call: &'a str, label: &str) -> Option<Option<&'a str>> {
    let rest = &call[call.find(label)? + label.len()..];
    Some(rest.trim_start().strip_prefix('"').and_then(|r| r.split('"').next()))
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let text = &without_comments(text);
    let mut found = Vec::new();
    for (at, mark) in text.match_indices(".package(") {
        let call = inside(&text[at + mark.len()..]);
        let Some(address) = after(call, "url:").or_else(|| after(call, "id:")) else { continue };
        let pinned = call.contains("exact:")
            || call.contains(".exact(")
            // A commit from a variable is written elsewhere.
            || ["revision:", ".revision("].iter().any(|l| after(call, l).is_some_and(|r| r.is_none_or(is_commit)));
        if pinned {
            continue;
        }
        let address = address.unwrap_or_default();
        let name = address.trim_end_matches('/').trim_end_matches(".git").rsplit('/').next().unwrap_or(address);
        // What follows the address says which versions.
        let requirement = call.split_once(',').map_or("", |c| c.1).trim();
        let spec = requirement.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = line_of(text, if requirement.is_empty() { call } else { requirement });
        found.push(Open::new(line, name, if spec.is_empty() { "any version".to_owned() } else { spec }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_versions_and_commits_pin() {
        let sha = "0123456789012345678901234567890123456789";
        let text = format!(
            r#"// swift-tools-version:6.0
let package = Package(name: "x", dependencies: [
    .package(url: "https://example.org/o/a.git", exact: "1.0.0"),
    .package(url: "https://example.org/o/b", .exact("1.0.0")),
    .package(url: "https://example.org/o/c", revision: "{sha}"),
    .package(path: "../d"),
    // .package(url: "https://example.org/o/gone", from: "1.0.0"),
    .package(url: "https://example.org/o/e.git", from: "1.0.0"),
    .package(
        url: "https://example.org/o/f",
        branch: "main"
    ),
    .package(url: "https://example.org/o/g", "1.0.0"..<"2.0.0"),
    .package(url: "https://example.org/o/h", .upToNextMinor(from: "1.0.0")),
    .package(url: "https://example.org/o/i", revision: "abc123"),
], targets: [.target(name: "x", dependencies: [.product(name: "a", package: "a")])])"#
        );
        let found: Vec<(usize, String, String)> = unpinned(&text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(
            found,
            [
                open(8, "e", "from: \"1.0.0\""),
                open(11, "f", "branch: \"main\""),
                open(13, "g", "\"1.0.0\"..<\"2.0.0\""),
                open(14, "h", ".upToNextMinor(from: \"1.0.0\")"),
                open(15, "i", "revision: \"abc123\""),
            ]
        );
    }
}

//! What a `DESCRIPTION` leaves open. Its versions are ranges stated for others, and `renv.lock` pins what is used, so
//! only the repositories under `Remotes` need a commit.

use crate::pins::{Open, archive_is_open, is_commit};

pub(super) fn declares(name: &str) -> bool {
    name == "DESCRIPTION"
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    let mut remotes = false;
    for (at, line) in text.lines().enumerate() {
        let list = if let Some(rest) = line.strip_prefix("Remotes:") {
            remotes = true;
            rest
        } else if remotes && line.starts_with([' ', '\t']) {
            line
        } else {
            remotes = false;
            continue;
        };
        for remote in list.split(',').map(str::trim).filter(|r| !r.is_empty()) {
            let (kind, place) = remote.split_once("::").unwrap_or(("github", remote));
            let open = match kind {
                "local" => false,
                "url" => archive_is_open(place).unwrap_or(true),
                _ => !place.rsplit_once('@').is_some_and(|(_, reference)| is_commit(reference)),
            };
            if open {
                let (name, reference) = place.rsplit_once('@').unwrap_or((place, "default branch"));
                found.push(Open::new(at + 1, name, format!("git {reference}")));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes_need_a_commit() {
        let text = "Package: x\nImports: a (>= 1.0)\nRemotes: o/a, github::o/b@v1,\n    o/c@0123456789012345678901234567890123456789,\n    local::../d\nLicense: MIT\n";
        let found: Vec<(usize, String, String)> = unpinned(text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(found, [open(3, "o/a", "git default branch"), open(3, "o/b", "git v1")]);
    }
}

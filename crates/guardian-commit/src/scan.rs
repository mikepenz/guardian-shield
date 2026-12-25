//! Looks through the added lines of a change. Each sort of secret has its rule elsewhere; this only asks them.

use crate::{Finding, diff::File};
use guardian_secrets::{forms, is_env_file};

/// Stands where no part of a longer word does.
fn alone(text: &str, at: usize, length: usize) -> bool {
    let word = |c: char| c.is_alphanumeric();
    !text[..at].ends_with(word) && !text[at + length..].starts_with(word)
}

/// `known` are secrets of the person, to recognise them again.
pub fn files(files: &[File], known: &[String]) -> Vec<Finding> {
    let mut found = Vec::new();
    for file in files {
        let name = file.path.rsplit('/').next().unwrap_or_default();
        if file.new && is_env_file(name) {
            found.push(Finding::new(&file.path, 0, ".env file", String::new(), false, String::new()));
        }
        for (first, text) in &file.added {
            let line = |at: usize| first + text[..at].bytes().filter(|&b| b == b'\n').count();
            let start = found.len();
            found.extend(forms::find(text).into_iter().map(|m| Finding::new(&file.path, line(m.at), m.kind, m.hint(), m.sure, m.secret)));
            for secret in known {
                for (at, _) in text.match_indices(secret.as_str()).filter(|(at, _)| alone(text, *at, secret.len())) {
                    let line = line(at);
                    // What has a known form is told as that.
                    if !found[start..].iter().any(|f| f.line == line && (f.secret.contains(secret.as_str()) || secret.contains(&f.secret))) {
                        found.push(Finding::new(&file.path, line, "secret from your settings files", "…".into(), true, secret.clone()));
                    }
                }
            }
        }
    }
    found
}

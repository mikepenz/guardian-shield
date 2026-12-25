//! Looks through the added lines of a change. Each sort of secret has its rule elsewhere; this only asks them.

use crate::{Finding, diff::File};
use guardian_secrets::{forms, is_env_file, named};

/// `by_name` also warns about what only the name of a setting gives away.
pub fn files(files: &[File], by_name: bool) -> Vec<Finding> {
    let mut found = Vec::new();
    for file in files {
        let name = file.path.rsplit('/').next().unwrap_or_default();
        if file.new && is_env_file(name) {
            found.push(Finding::new(&file.path, 0, ".env file", String::new(), false, String::new()));
        }
        for (first, text) in &file.added {
            let line = |at: usize| first + text[..at].bytes().filter(|&b| b == b'\n').count();
            let known = forms::find(text);
            if by_name {
                // Where a known form has found something, the form tells it.
                let told = |at: &std::ops::Range<usize>| known.iter().any(|m| m.at < at.end && at.start < m.at + m.secret.len());
                for n in named::find(&file.path, text).into_iter().filter(|n| !told(&n.value)) {
                    let kind = if n.password { "possible password" } else { "possible secret" };
                    // Nothing of the value is kept, so nothing of it can be told.
                    found.push(Finding::new(&file.path, line(n.at), kind, n.name.to_owned(), false, String::new()));
                }
            }
            found.extend(known.into_iter().map(|m| Finding::new(&file.path, line(m.at), m.kind, m.hint(), m.sure, m.secret)));
        }
    }
    found
}

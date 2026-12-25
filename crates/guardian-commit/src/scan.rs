//! Looks through the added lines of a change. Each sort of secret has its rule elsewhere; this only asks them.

use crate::{Finding, diff::File};
use guardian_secrets::{forms, is_env_file};

pub fn files(files: &[File]) -> Vec<Finding> {
    let mut found = Vec::new();
    for file in files {
        let name = file.path.rsplit('/').next().unwrap_or_default();
        if file.new && is_env_file(name) {
            found.push(Finding::new(&file.path, 0, ".env file", String::new(), false, String::new()));
        }
        for (first, text) in &file.added {
            let line = |at: usize| first + text[..at].bytes().filter(|&b| b == b'\n').count();
            found.extend(forms::find(text).into_iter().map(|m| Finding::new(&file.path, line(m.at), m.kind, m.hint(), m.sure, m.secret)));
        }
    }
    found
}

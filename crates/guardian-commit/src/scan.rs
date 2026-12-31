//! Looks through the added lines of a change. Each sort of secret has its rule elsewhere; this only asks them.

use crate::{Finding, diff::File};
use guardian_secrets::{
    engine::{self, Detector, Forms, Names, Rules},
    is_env_file,
};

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
            // Where a known form has found something, the form tells it.
            let forms = Forms { locked_keys: true };
            let names = Names(&file.path);
            let detectors: &[&dyn Detector] = if by_name { &[&forms, &Rules, &names] } else { &[&forms, &Rules] };
            found.extend(
                engine::detect(text, detectors)
                    .into_iter()
                    .map(|d| Finding::new(&file.path, line(d.at), d.label, d.hint, d.sure, d.secret)),
            );
        }
    }
    found
}

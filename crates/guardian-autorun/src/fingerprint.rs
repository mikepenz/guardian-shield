//! One value for what an entry is and what it runs, which changes when any of it does.

use crate::{
    entry::Entry,
    runs::{Content, Run},
};
use aws_lc_rs::digest::{Context, SHA256};

pub fn of(entry: &Entry, runs: &[Run]) -> String {
    let mut hash = Context::new(&SHA256);
    // Every part with its length, so that two lists of parts cannot read the same.
    let mut add = |part: &[u8]| {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part);
    };
    add(entry.source.as_bytes());
    add(format!("{:?}", entry.trigger).as_bytes());
    add(entry.name.as_deref().unwrap_or_default().as_bytes());
    let command = entry.command.text();
    add(command.as_bytes());
    if command.is_empty() {
        add(entry.written.as_bytes());
    }
    let mut runs: Vec<&Run> = runs.iter().collect();
    runs.sort_by(|a, b| a.named.cmp(&b.named));
    for run in runs {
        add(run.named.as_bytes());
        match &run.content {
            Content::File { bytes, size } => {
                add(&size.to_le_bytes());
                add(bytes);
            }
            Content::Script(text) => add(text.as_bytes()),
            Content::Outside => add(b"outside"),
        }
    }
    hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

//! Takes a secret out of the conversations. The only part of this crate that changes files, and only those of the
//! agents' conversations.
//!
//! The secret is overwritten with `*`, the way that the format of each file allows. No copy is kept, as it would hold
//! the secret.

use super::{Cache, Job, at_once, look, read};
use crate::Unread;
use aho_corasick::AhoCorasick;
use serde::Serialize;
use std::{
    collections::BTreeSet,
    io,
    ops::Range,
    path::{Path, PathBuf},
};

/// Shorter parts of a secret may stand in ordinary text, so they are only overwritten where the secret itself is told.
const WORTH_SEARCHING: usize = 10;

#[derive(Serialize, Debug, Default)]
pub struct Removed {
    /// How often it was overwritten, and in how many files.
    pub places: usize,
    pub files: usize,
    pub failed: Vec<Unread>,
    /// It is still found, in a file that could not be changed or in a way of writing it that is not known.
    pub left: bool,
}

/// Overwrites the secret that the last look told as `id` in every conversation that holds it.
pub fn remove(home: &Path, projects: &[PathBuf], cache: &mut Cache, id: &str) -> Result<Removed, &'static str> {
    let (found, jobs, needles) = look(home, projects, cache);
    let Some(identity) = found.leaks.iter().find(|l| l.id == id).map(|l| l.identity) else {
        return Err("It is not in your conversations any more. Look again.");
    };
    let holds = |job: &Job| cache.files.get(&job.file).is_some_and(|(_, seen)| seen.iter().any(|s| s.identity == identity));
    let mut removed = Removed::default();

    // How it is written, as the files that hold it tell. A key is written as several lines, each of them a part.
    let mut parts: BTreeSet<String> = needles.spellings(identity).map(str::to_owned).collect();
    let holders: Vec<bool> = jobs.iter().map(holds).collect();
    for (job, _) in jobs.iter().zip(&holders).filter(|(_, holds)| **holds) {
        let read = job.format.read(&job.file, &mut |piece| {
            let text = String::from_utf8_lossy(piece.bytes);
            for span in told(&text, &needles, identity) {
                parts.extend(text.get(span).map(str::to_owned));
            }
        });
        if let Err(e) = read {
            removed.failed.push(Unread { file: job.file.clone(), why: e.to_string() });
        }
    }
    parts.retain(|p| p.len() >= WORTH_SEARCHING);
    let search = AhoCorasick::new(&parts).map_err(|_| "It is too long to be searched for.")?;

    // The largest come first, so the threads end at about the same time.
    let all: Vec<(&Job, bool)> = jobs.iter().zip(holders).collect();
    let done = at_once(&all, |&(job, holds)| {
        job.format.overwrite(&job.file, &mut |bytes| {
            let mut spans: Vec<Range<usize>> = search.find_overlapping_iter(bytes).map(|m| m.start()..m.end()).collect();
            // Also what only the look for secrets tells, such as a short password. Its places count in the bytes of the
            // file only if the block is text throughout.
            if holds && let Ok(text) = std::str::from_utf8(bytes) {
                spans.extend(told(text, &needles, identity));
            }
            spans
        })
    });
    for (at, places) in done {
        let file = &all[at].0.file;
        match places {
            Ok(0) => {}
            Ok(places) => {
                removed.places += places;
                removed.files += 1;
                cache.files.remove(file);
            }
            // Gone since it was listed, and the secret with it.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => removed.failed.push(Unread { file: file.clone(), why: e.to_string() }),
        }
    }
    removed.left = look(home, projects, cache).0.leaks.iter().any(|l| l.identity == identity);
    Ok(removed)
}

/// Where the secret stands in a text, as the look for secrets tells it: in one stretch, or one for each line of a key.
fn told(text: &str, needles: &read::Needles, identity: u64) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    for found in read::find(text, needles) {
        if found.known.unwrap_or_else(|| super::identity(&found.secret)) != identity {
            continue;
        }
        let whole = |secret: &str| !secret.is_empty() && text.get(found.at..).is_some_and(|t| t.starts_with(secret));
        match () {
            () if found.secret.is_empty() => spans.push(found.at..found.end),
            () if whole(&found.secret) => spans.push(found.at..found.at + found.secret.len()),
            () => spans.extend(lines(text, found.at, &found.secret)),
        }
    }
    spans
}

/// As far from its first line as the lines of one key reach.
const REACH: usize = 64 << 10;

/// Where the lines of a key stand, whose text joined is `secret`. Empty if they cannot all be told.
fn lines(text: &str, from: usize, secret: &str) -> Vec<Range<usize>> {
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    let bytes = &text.as_bytes()[..text.len().min(from + REACH)];
    let (mut at, mut rest, mut spans) = (from, secret.as_bytes(), Vec::new());
    while !rest.is_empty() {
        let Some(&byte) = bytes.get(at) else { return Vec::new() };
        // A written-out line end is not part of the key, though its letter could be.
        if byte == b'\\' {
            at += 2;
        } else if !base64(byte) {
            at += 1;
        } else {
            let run = &bytes[at..at + bytes[at..].iter().take_while(|&&b| base64(b)).count()];
            if rest.starts_with(run) {
                spans.push(at..at + run.len());
                rest = &rest[run.len()..];
            }
            at += run.len();
        }
    }
    spans
}

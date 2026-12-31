//! Takes a secret out of the conversations. The only part of this crate that changes files, and only those of the
//! agents' conversations.
//!
//! The secret is overwritten with `*` where it stands, so nothing in a file moves: an agent that is still writing to it
//! only adds to its end, and loses nothing. No copy is kept, as it would hold the secret.

use super::{Cache, Job, at_once, look, read};
use crate::{
    Unread,
    engine::{self, Forms},
};
use aho_corasick::AhoCorasick;
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io,
    ops::Range,
    os::unix::fs::FileExt as _,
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
        let read = read::blocks(&job.file, |_, bytes| {
            let text = String::from_utf8_lossy(bytes);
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
        overwrite(&job.file, |bytes| {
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
    for found in engine::detect(text, &[&Forms { locked_keys: false }, needles]) {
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

/// Writes `*` over the stretches that `find` names in each block of a file, and says how many there were.
fn overwrite(path: &Path, mut find: impl FnMut(&[u8]) -> Vec<Range<usize>>) -> io::Result<usize> {
    let mut found: Vec<(u64, Vec<u8>)> = Vec::new();
    read::blocks(path, |start, bytes| {
        let mut spans = find(bytes);
        spans.sort_by_key(|s| (s.start, s.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for span in spans {
            match merged.last_mut() {
                Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                _ => merged.push(span),
            }
        }
        for span in merged {
            let span = spare_escapes(bytes, span);
            if !span.is_empty() {
                found.push((start + span.start as u64, bytes[span].to_vec()));
            }
        }
    })?;
    if found.is_empty() {
        return Ok(0);
    }
    let file: File = OpenOptions::new().read(true).write(true).open(path)?;
    let mut done = 0;
    for (at, was) in &found {
        // The file may have been written anew since it was read. Then nothing is written where the secret was.
        let mut is = vec![0; was.len()];
        file.read_exact_at(&mut is, *at)?;
        if is != *was {
            return Err(io::Error::other("It changed while the secret was removed. Try again."));
        }
        file.write_all_at(&vec![b'*'; was.len()], *at)?;
        done += 1;
    }
    file.sync_all()?;
    Ok(done)
}

/// Leaves a stretch of a line of JSON so that the line still reads: no half of a `\"` is overwritten.
fn spare_escapes(bytes: &[u8], mut span: Range<usize>) -> Range<usize> {
    let slashes = |to: usize| bytes[..to].iter().rev().take_while(|&&b| b == b'\\').count();
    // An odd number of `\` before the start makes its first character part of an escape.
    if slashes(span.start) % 2 == 1 {
        span.start += 1;
    }
    if !span.is_empty() && slashes(span.end) % 2 == 1 {
        span.end -= 1;
    }
    span
}

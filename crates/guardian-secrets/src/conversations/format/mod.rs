//! How the files of conversations are written: each sort has a module of its own, which reads one and overwrites parts
//! of it. An agent's store says which sort its files are.

mod database;
mod packed;
pub mod plain;

pub use database::Database;
pub use packed::Packed;
pub use plain::{Plain, blocks};

use super::Stamp;
use std::{fs, io, ops::Range, path::Path};

/// A stretch of a conversation, as the look for secrets gets it.
pub struct Piece<'a> {
    pub bytes: &'a [u8],
    /// The number of its first line in the file. `None` where a file has no lines, as a database.
    pub line: Option<usize>,
    /// What the file says about it beside its text.
    pub about: About,
}

#[derive(Default, Clone, Debug)]
pub struct About {
    pub conversation: Option<String>,
    pub folder: Option<String>,
    pub day: Option<String>,
}

/// Names the stretches of a piece that are to be overwritten.
pub type Find<'a> = dyn FnMut(&[u8]) -> Vec<Range<usize>> + 'a;

pub trait Format: Sync {
    /// Gives `each` the file, a piece at a time.
    fn read(&self, path: &Path, each: &mut dyn FnMut(Piece)) -> io::Result<()>;
    /// Writes `*` over the stretches that `find` names, and says how many there were. A file that changes meanwhile is
    /// left alone and told.
    fn overwrite(&self, path: &Path, find: &mut Find) -> io::Result<usize>;
    /// What tells that a file has changed.
    fn stamp(&self, _path: &Path, meta: &fs::Metadata) -> Stamp {
        Stamp { len: meta.len(), modified: meta.modified().ok() }
    }
}

/// The stretches in order, those that touch put together, and none that would leave half of a `\"` in a line of JSON.
pub fn masks(bytes: &[u8], mut spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    spans.sort_by_key(|s| (s.start, s.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    let slashes = |to: usize| bytes[..to].iter().rev().take_while(|&&b| b == b'\\').count();
    merged
        .into_iter()
        .map(|mut span| {
            // An odd number of `\` before the start makes its first character part of an escape.
            if slashes(span.start) % 2 == 1 {
                span.start += 1;
            }
            if !span.is_empty() && slashes(span.end) % 2 == 1 {
                span.end -= 1;
            }
            span
        })
        .filter(|s| !s.is_empty())
        .collect()
}

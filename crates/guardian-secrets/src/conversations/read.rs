//! Looking for secrets in one file of a conversation, a piece at a time.

use super::{
    Origin,
    format::{Format, plain},
    identity,
};
use crate::{
    Kind,
    engine::{self, Detection, Detector, Forms, Rules},
    known::Known,
    values,
};
use aho_corasick::{AhoCorasick, MatchKind};
use std::{collections::HashMap, io, path::Path};

/// A secret in one file, without the secret.
pub struct Seen {
    pub identity: u64,
    /// Empty if only its value told it.
    pub form: &'static str,
    pub kind: Kind,
    pub hint: String,
    pub line: usize,
    pub times: usize,
    pub origin: Origin,
}

/// The values from files, ready to be looked for together.
pub struct Needles {
    engine: Option<AhoCorasick>,
    /// Which value each pattern stands for.
    of: Vec<u64>,
    patterns: Vec<String>,
    known: HashMap<u64, Known>,
    pub fingerprint: u64,
}

impl Needles {
    pub fn new(known: Vec<Known>) -> Self {
        let (mut patterns, mut of, mut by_identity) = (Vec::new(), Vec::new(), HashMap::new());
        for mut one in known {
            let value = std::mem::take(&mut one.value);
            if !worth_looking_for(&value) {
                continue;
            }
            let identity = identity(&value);
            if by_identity.contains_key(&identity) {
                continue;
            }
            // In a line of JSON, quotes and backslashes are written with one more.
            let written = serde_json::to_string(&value).unwrap_or_default();
            let written = written.get(1..written.len().saturating_sub(1)).unwrap_or_default();
            if !written.is_empty() && written != value {
                patterns.push(written.to_owned());
                of.push(identity);
            }
            patterns.push(value);
            of.push(identity);
            by_identity.insert(identity, one);
        }
        let mut all = of.clone();
        all.sort_unstable();
        let fingerprint = all.iter().fold(by_identity.len() as u64, |h, &i| h.rotate_left(5) ^ i);
        // Values that are too many or too long for one search are left to their forms.
        let engine =
            (!patterns.is_empty()).then(|| AhoCorasick::builder().match_kind(MatchKind::LeftmostLongest).build(&patterns).ok()).flatten();
        Self { engine, of, patterns, known: by_identity, fingerprint }
    }
    pub fn known(&self, identity: u64) -> Option<&Known> {
        self.known.get(&identity)
    }
    /// How a value is looked for: as it is, and as a line of JSON writes it.
    pub fn spellings(&self, identity: u64) -> impl Iterator<Item = &str> {
        self.of.iter().zip(&self.patterns).filter(move |(of, _)| **of == identity).map(|(_, p)| p.as_str())
    }
}

/// Short and word-like values stand in any text.
fn worth_looking_for(value: &str) -> bool {
    let distinct = value.bytes().collect::<std::collections::HashSet<_>>().len();
    let letters_only = value.bytes().all(|b| b.is_ascii_alphabetic() || matches!(b, b'-' | b'_'));
    value.len() >= 10
        && distinct >= 6
        && !value.bytes().all(|b| b.is_ascii_digit())
        && !value.contains('\n')
        && (!letters_only || value.len() >= 24)
        && values::is_real(value)
}

/// The values from files are one more way to tell a secret.
impl Detector for Needles {
    fn detect(&self, text: &str) -> Vec<Detection> {
        let hits = self.engine.iter().flat_map(|e| e.find_iter(text));
        hits.filter_map(|hit| {
            let value = self.of[hit.pattern().as_usize()];
            let known = self.known(value)?;
            Some(Detection {
                at: hit.start(),
                end: hit.end(),
                label: "",
                kind: known.kind,
                hint: known.hint.clone(),
                sure: false,
                secret: String::new(),
                known: Some(value),
            })
        })
        .collect()
    }
}

/// Every secret in a text of a conversation: by its form, by a rule, or as a value of a file.
pub(super) fn find(text: &str, needles: &Needles) -> Vec<Detection> {
    engine::detect(text, &[&Forms { locked_keys: false }, &Rules, needles])
}

/// Adds what a text of whole lines holds. `first` is the number of its first line, if it has one, `head` the first line
/// of its file.
pub(super) fn block(text: &str, first: Option<usize>, head: &str, needles: &Needles, seen: &mut Vec<Seen>, origin: &mut Origins) {
    let (mut line, mut at) = (first.unwrap_or_default(), 0);
    for found in find(text, needles) {
        line += text.as_bytes().get(at..found.at).map_or(0, newlines);
        at = found.at;
        // A secret that also lies in a file goes by that value, so that both are told as one.
        let identity = found.known.unwrap_or_else(|| identity(&found.secret));
        if let Some(before) = seen.iter_mut().find(|s| s.identity == identity) {
            before.times += 1;
            continue;
        }
        let from = text.as_bytes()[..found.at].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let to = text.as_bytes()[found.at..].iter().position(|&b| b == b'\n').map_or(text.len(), |i| found.at + i);
        let origin = origin(head, text.get(from..to).unwrap_or_default());
        let line = first.map_or(0, |_| line);
        seen.push(Seen { identity, form: found.label, kind: found.kind, hint: found.hint, line, times: 1, origin });
    }
}

fn newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

/// Where a line is from, given the first line of its file and the line.
pub(super) type Origins<'a> = dyn FnMut(&str, &str) -> Origin + 'a;

pub(super) fn file(
    path: &Path,
    format: &dyn Format,
    needles: &Needles,
    mut origin: impl FnMut(&str, &str) -> Origin,
) -> io::Result<Vec<Seen>> {
    let mut seen = Vec::new();
    let mut head = None;
    format.read(path, &mut |piece| {
        let text = String::from_utf8_lossy(piece.bytes);
        // Only a file of lines has a first one that says something about the others. One that is too long to keep does
        // not.
        let first = || text.lines().next().filter(|l| l.len() <= plain::BLOCK).unwrap_or_default().to_owned();
        let head: &str = match piece.line {
            Some(_) => head.get_or_insert_with(first),
            None => "",
        };
        let about = piece.about;
        let mut origin = |head: &str, line: &str| {
            let said = origin(head, line);
            Origin {
                conversation: about.conversation.clone().or(said.conversation),
                folder: about.folder.clone().or(said.folder),
                day: about.day.clone().or(said.day),
            }
        };
        block(&text, piece.line, head, needles, &mut seen, &mut origin);
    })?;
    Ok(seen)
}

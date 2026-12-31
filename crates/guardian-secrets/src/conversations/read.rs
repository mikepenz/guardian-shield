//! Going through one file of a conversation, a block of whole lines at a time: they grow to hundreds of megabytes.

use super::{Origin, identity};
use crate::{
    Kind,
    engine::{self, Detection, Detector, Forms, Rules},
    known::Known,
    values,
};
use aho_corasick::{AhoCorasick, MatchKind};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read as _},
    path::Path,
};

const BLOCK: usize = 4 << 20;
/// A longer line is searched in pieces.
const MOST_LINE: usize = 64 << 20;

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

/// Adds what a block of whole lines holds. `first` is the number of its first line, `head` the first line of its file.
pub(super) fn block(text: &str, first: usize, head: &str, needles: &Needles, seen: &mut Vec<Seen>, origin: &mut Origins) {
    let (mut line, mut at) = (first, 0);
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
        seen.push(Seen { identity, form: found.label, kind: found.kind, hint: found.hint, line, times: 1, origin });
    }
}

fn newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

/// Where a line is from, given the first line of its file and the line.
pub(super) type Origins<'a> = dyn FnMut(&str, &str) -> Origin + 'a;

/// Gives `each` the file a block of whole lines at a time, with where it starts.
pub(super) fn blocks(path: &Path, mut each: impl FnMut(u64, &[u8])) -> io::Result<()> {
    let mut file = File::open(path)?;
    let (mut held, mut start) = (Vec::new(), 0);
    loop {
        let before = held.len();
        let read = (&mut file).take(BLOCK as u64).read_to_end(&mut held)?;
        // Up to the last line end, unless there is no more to come or one line fills all there is room for.
        let whole = match held[before..].iter().rposition(|&b| b == b'\n') {
            _ if read == 0 => held.len(),
            Some(end) => before + end + 1,
            None if held.len() >= MOST_LINE => held.len(),
            None => continue,
        };
        if whole > 0 {
            each(start, &held[..whole]);
            start += whole as u64;
            held.drain(..whole);
        }
        if read == 0 {
            return Ok(());
        }
    }
}

pub(super) fn file(path: &Path, needles: &Needles, mut origin: impl FnMut(&str, &str) -> Origin) -> io::Result<Vec<Seen>> {
    let (mut seen, mut line) = (Vec::new(), 1);
    let mut head = None;
    blocks(path, |_, bytes| {
        let text = String::from_utf8_lossy(bytes);
        // A first line that is too long to keep says nothing that is looked for.
        let head = head.get_or_insert_with(|| text.lines().next().filter(|l| l.len() <= BLOCK).unwrap_or_default().to_owned());
        block(&text, line, head, needles, &mut seen, &mut origin);
        line += newlines(bytes);
    })?;
    Ok(seen)
}

//! Secrets that only their name gives away, as in `password = "…"`. This guesses, so what it finds is only worth a
//! warning. A value is judged here and goes nowhere: what is told is where it is and what it is called.

pub(crate) mod name;
mod path;
mod value;

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use std::{ops::Range, sync::LazyLock};

/// Parts of names, of which one is in every name that counts. In any case of letters.
static MARKS: LazyLock<AhoCorasick> = LazyLock::new(|| {
    let mut marks: Vec<String> =
        ["password", "passwd", "pwd", "passphrase", "_pass", "secret", "token", "credential"].map(str::to_owned).into();
    // Written together, or with any of these between.
    for (a, b) in [("api", "key"), ("access", "key"), ("private", "key")] {
        marks.extend(["", "_", "-", ".", " "].map(|between| format!("{a}{between}{b}")));
    }
    AhoCorasick::builder().kind(Some(AhoCorasickKind::DFA)).ascii_case_insensitive(true).build(marks).expect("the marks are few and short")
});

/// Lines longer than this are of minified or generated files.
const LINE: usize = 1000;
/// Of a name, on each side of the mark.
const NAME: usize = 60;

/// Something that looks like a secret by its name.
pub struct Named<'a> {
    /// Where the name starts.
    pub at: usize,
    /// Where the value is, to tell whether something else has found it already.
    pub value: Range<usize>,
    /// What the setting is called, which is all of it that may be shown.
    pub name: &'a str,
    /// Called a password, not a token or key.
    pub password: bool,
}

/// Those in `text`, which was added to the file at `path`. The path says how the file is read, or that it is not.
pub fn find<'a>(path: &str, text: &'a str) -> Vec<Named<'a>> {
    let Some(settings) = path::read(path) else { return Vec::new() };
    let mut found = Vec::new();
    // Up to where the text has been dealt with.
    let mut done = 0;
    for mark in MARKS.find_iter(text) {
        if mark.start() < done {
            continue;
        }
        let name = identifier(text, mark.start(), mark.end());
        done = name.end;
        let Some(password) = name::says(&text[name.clone()]) else { continue };
        if in_long_line(text.as_bytes(), name.start) {
            continue;
        }
        let Some(value) = assigned(text, name.clone(), settings) else { continue };
        if value::is_secret(&text[value.clone()], password) {
            done = value.end;
            found.push(Named { at: name.start, value, name: &text[name], password });
        }
    }
    found
}

/// The whole name around a mark.
fn identifier(text: &str, from: usize, to: usize) -> Range<usize> {
    let part = |b: &&u8| b.is_ascii_alphanumeric() || matches!(**b, b'_' | b'.' | b'-');
    let bytes = text.as_bytes();
    let start = from - bytes[..from].iter().rev().take(NAME).take_while(part).count();
    let end = to + bytes[to..].iter().take(NAME).take_while(part).count();
    let edge = |c: char| c == '.' || c == '-';
    let whole = &text[start..end];
    let start = start + whole.len() - whole.trim_start_matches(edge).len();
    start..start + whole.trim_matches(edge).len()
}

fn in_long_line(text: &[u8], at: usize) -> bool {
    let from = at.saturating_sub(LINE);
    let to = text.len().min(at + LINE);
    let start = text[from..at].iter().rposition(|&b| b == b'\n').map(|i| from + i + 1).or((from == 0).then_some(0));
    let end = text[at..to].iter().position(|&b| b == b'\n').map(|i| at + i).or((to == text.len()).then_some(to));
    start.zip(end).is_none_or(|(start, end)| end - start > LINE)
}

/// Where the value is that the text gives to the name at `name`. It has to stand in quotes, but for settings.
fn assigned(text: &str, name: Range<usize>, settings: bool) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let blanks = |from: usize| from + bytes[from..].iter().take_while(|&&b| b == b' ' || b == b'\t').count();
    let is = |at: usize, wanted: &[u8]| bytes.get(at).is_some_and(|b| wanted.contains(b));
    let mut at = name.end;
    // `<password>…</password>`
    if is(at, b">") && name.start > 0 && is(name.start - 1, b"<") {
        let length = text[at + 1..].find(['<', '\n'])?;
        return text[at + 1 + length..].starts_with("</").then(|| at + 1..at + 1 + length);
    }
    // The end of `"password":` and of `['password'] =`.
    at += usize::from(is(at, b"\"'`"));
    at += usize::from(is(at, b"]"));
    at = blanks(at);
    let sign = ["=>", ":=", "=", ":"].into_iter().find(|s| bytes[at..].starts_with(s.as_bytes()))?;
    at += sign.len();
    // `==`, `=~` and `::` give nothing to a name.
    if (sign == "=" && is(at, b"=~")) || (sign == ":" && is(at, b":")) {
        return None;
    }
    // In code, a type may stand between, as in `password: &str = "…"`.
    if sign == ":" && !settings && !is(blanks(at), b"\"'`") {
        let kind = bytes[at..].iter().take(40).position(|&b| !(b.is_ascii_alphanumeric() || b"_&'<>[]?.| ".contains(&b)))?;
        at += kind;
        if !is(at, b"=") || is(at + 1, b"=") {
            return None;
        }
        at += 1;
    }
    let after = at;
    at = blanks(at);
    // As in `b"…"` and `r"…"`.
    at += usize::from(is(at, b"rbu") && is(at + 1, b"\"'"));
    if is(at, b"\"'`") {
        let quote = bytes[at];
        let mut escaped = false;
        let length = bytes[at + 1..].iter().take_while(|&&b| b != b'\n').position(|&b| {
            let end = b == quote && !escaped;
            escaped = b == b'\\' && !escaped;
            end
        })?;
        return Some(at + 1..at + 1 + length);
    }
    // Without quotes it is the rest of the line. YAML wants a blank after `:`, and its tags and anchors are no values.
    if !settings || (sign == ":" && at == after) || is(at, b"&*!|>\n") {
        return None;
    }
    let line = text[at..].split('\n').next()?;
    let value = line.split(" #").next()?.split(" ;").next()?.trim_end();
    Some(at..at + value.len())
}

#[cfg(test)]
mod tests;

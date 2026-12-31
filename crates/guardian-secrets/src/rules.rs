//! The rules of Betterleaks, kept as data in `rules/` and made from their release by `scripts/rules.py`. They add the
//! services that have no form of their own in [`crate::forms`]. Those stay the better judges, so a rule only ever warns.
//!
//! Each rule is a regular expression with keywords, and is only run near one of them. None is compiled before then.

use crate::{forms, values};
use aho_corasick::{AhoCorasick, AhoCorasickKind};
use regex::bytes::{Regex, RegexBuilder};
use serde::Deserialize;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    ops::Range,
    sync::{LazyLock, OnceLock},
};

/// How far from a keyword the secret of its rule may stand.
const BEHIND: usize = 256;
const AHEAD: usize = 1024;
/// Some repeat a class a thousand times, which takes room.
const SIZE_LIMIT: usize = 32 << 20;

#[derive(Deserialize)]
struct File {
    rules: Vec<Declared>,
}

#[derive(Deserialize)]
struct Declared {
    id: String,
    regex: String,
    keywords: Vec<String>,
    /// What the secret has to be above, in bits for each character.
    #[serde(default)]
    entropy: f32,
    /// The group that holds the secret. Without it, the first that holds anything.
    #[serde(default)]
    group: usize,
}

struct Rule {
    label: String,
    declared: Declared,
    compiled: OnceLock<Option<Regex>>,
}

impl Rule {
    fn regex(&self) -> Option<&Regex> {
        // Not for Unicode: `\b` and `\w` mean ASCII, as they do where the rules come from.
        let build = || RegexBuilder::new(&self.declared.regex).unicode(false).size_limit(SIZE_LIMIT).build().ok();
        self.compiled.get_or_init(build).as_ref()
    }
}

struct Engine {
    rules: Vec<Rule>,
    keywords: AhoCorasick,
    /// The rules of each keyword.
    of: Vec<Vec<usize>>,
}

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let file: File = serde_json::from_str(include_str!("../rules/betterleaks.json")).expect("the rules are made by scripts/rules.py");
    let mut keywords = BTreeMap::<&str, Vec<usize>>::new();
    for (i, rule) in file.rules.iter().enumerate() {
        rule.keywords.iter().for_each(|k| keywords.entry(k).or_default().push(i));
    }
    let engine = AhoCorasick::builder()
        .kind(Some(AhoCorasickKind::DFA))
        .ascii_case_insensitive(true)
        .build(keywords.keys())
        .expect("the keywords are few and short");
    let of = keywords.into_values().collect();
    let rules = file.rules.into_iter().map(|declared| Rule { label: label(&declared.id), declared, compiled: OnceLock::new() }).collect();
    Engine { rules, keywords: engine, of }
});

/// `airtable-api-key` reads `Airtable api key`.
fn label(id: &str) -> String {
    let words = id.replace('-', " ");
    let mut chars = words.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Something that a rule found.
pub struct Found {
    pub at: usize,
    pub label: &'static str,
    /// Never print this.
    pub secret: String,
}

/// Written-out line ends, tabs and quotes, as in a line of JSON, taken as blanks: rules expect the secret after a blank
/// or a line end, not after the `n` of `\n`. Nothing moves.
fn unescaped(part: &[u8]) -> Cow<'_, [u8]> {
    if !part.contains(&b'\\') {
        return Cow::Borrowed(part);
    }
    let mut out = part.to_vec();
    let mut at = 0;
    while at + 1 < out.len() {
        if out[at] != b'\\' {
            at += 1;
            continue;
        }
        match out[at + 1] {
            b'n' | b't' | b'r' => out[at..at + 2].fill(b' '),
            b'"' => out[at] = b' ',
            _ => {}
        }
        at += 2;
    }
    Cow::Owned(out)
}

/// Bits for each character.
fn entropy(text: &str) -> f32 {
    let mut count = [0u32; 256];
    text.bytes().for_each(|b| count[usize::from(b)] += 1);
    let length = text.len() as f32;
    count.iter().filter(|&&n| n > 0).map(|&n| n as f32 / length).map(|share| -share * share.log2()).sum()
}

/// The stretches of the text around the keywords of each rule, those that touch put together.
fn near(engine: &Engine, text: &str) -> BTreeMap<usize, Vec<Range<usize>>> {
    let mut near = BTreeMap::<usize, Vec<Range<usize>>>::new();
    for hit in engine.keywords.find_overlapping_iter(text) {
        // In the middle of encoded data every short word turns up, and no rule's secret follows it there.
        if forms::is_encoded(&text.as_bytes()[..hit.start()]) {
            continue;
        }
        let part = hit.start().saturating_sub(BEHIND)..text.len().min(hit.end() + AHEAD);
        for &rule in &engine.of[hit.pattern().as_usize()] {
            let parts = near.entry(rule).or_default();
            match parts.last_mut() {
                Some(last) if part.start <= last.end => {
                    *last = last.start.min(part.start)..last.end.max(part.end);
                }
                _ => parts.push(part.clone()),
            }
        }
    }
    near
}

/// What the rules find, in the order of the text. One stretch of it is told once, by the first rule.
pub fn find(text: &str) -> Vec<Found> {
    let engine = &*ENGINE;
    let mut found: Vec<Found> = Vec::new();
    for (rule, parts) in near(engine, text) {
        let rule = &engine.rules[rule];
        let Some(regex) = rule.regex() else { continue };
        for part in parts {
            let haystack = unescaped(&text.as_bytes()[part.clone()]);
            for captures in regex.captures_iter(&haystack) {
                let group = match rule.declared.group {
                    0 => captures.iter().skip(1).flatten().find(|m| !m.is_empty()),
                    n => captures.get(n),
                };
                let Some(secret) = group.or_else(|| captures.get(0)) else { continue };
                let at = part.start + secret.start();
                // The text as it stands, not as the rule was given it.
                let Some(secret) = text.get(at..part.start + secret.end()) else { continue };
                let real = !secret.is_empty()
                    && entropy(secret) > rule.declared.entropy
                    && values::is_real(secret)
                    && !forms::is_filler(secret)
                    && forms::begins(text, at);
                if real {
                    found.push(Found { at, label: &rule.label, secret: secret.to_owned() });
                }
            }
        }
    }
    // The sort keeps the order of the rules among those that start at one place.
    found.sort_by_key(|f| f.at);
    let mut end = 0;
    found.retain(|f| {
        let free = f.at >= end;
        if free {
            end = f.at + f.secret.len();
        }
        free
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua";

    /// An Airtable token, built here so that this file holds none.
    fn airtable() -> String {
        let hex: String = "9f3a1c7e5b2d8046".repeat(4);
        format!("{}{}.{hex}", concat!("pa", "t"), &RUN[..14])
    }

    #[test]
    fn every_rule_compiles() {
        let engine = &*ENGINE;
        assert!(engine.rules.len() > 400, "{}", engine.rules.len());
        let broken: Vec<&str> = engine.rules.iter().filter(|r| r.regex().is_none()).map(|r| r.declared.id.as_str()).collect();
        assert!(broken.is_empty(), "{broken:?}");
        for rule in &engine.rules {
            let groups = rule.regex().map_or(0, Regex::captures_len);
            assert!(rule.declared.group < groups, "{}", rule.declared.id);
        }
    }

    #[test]
    fn a_rule_finds_its_secret_near_its_keyword() {
        let token = airtable();
        let texts = [
            format!("AIRTABLE_TOKEN={token}"),
            // As a line of a conversation holds it, after written-out line ends and quotes.
            format!(r#"{{"text":"the airtable token is\n{token}\n"}}"#),
            format!(r#"{{"text":"airtable = \"{token}\""}}"#),
        ];
        for text in &texts {
            let found = find(text);
            let [one] = found.as_slice() else { panic!("{text}: {}", found.len()) };
            assert_eq!((one.secret.as_str(), one.at), (token.as_str(), text.find(&token).unwrap()), "{text}");
            assert!(one.label.starts_with("Airtable"), "{}", one.label);
        }
    }

    #[test]
    fn far_from_a_keyword_or_too_plain_is_nothing() {
        let token = airtable();
        assert!(find(&token).is_empty());
        assert!(find(&format!("airtable {} {token}", "word ".repeat(400))).is_empty());
        let plain = format!("{}{}.{}", concat!("pa", "t"), "a".repeat(14), "0".repeat(64));
        assert!(find(&format!("airtable {plain}")).is_empty());
        // In the middle of a word.
        assert!(find(&format!("airtable x{token}")).is_empty());
    }
}

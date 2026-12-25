//! AWS: the id of an access key, and the secret key where a line says that it is one.

use super::{Match, Token, is_filler};

const KIND: &str = "AWS access key";

const ID: Token = Token { kind: KIND, prefixes: &["AKIA", "ASIA"], body: |b| b.is_ascii_uppercase() || b.is_ascii_digit(), judge: |random| (random.len() == 16).then_some(true) };

/// The secret key has no form of its own, so only the name before it gives it away.
fn secret_keys(text: &str, found: &mut Vec<Match>) {
    const NAMES: [&str; 2] = ["secret_access_key", "secretaccesskey"];
    let lower = text.to_ascii_lowercase();
    for name in NAMES {
        for (at, _) in lower.match_indices(name) {
            let line = text[at + name.len()..].split('\n').next().unwrap_or_default();
            let start = line.find(|c: char| !matches!(c, ' ' | '\t' | '=' | ':' | '"' | '\'' | '>')).unwrap_or(line.len());
            let value = line[start..].split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '/' | '+'))).next().unwrap_or_default();
            let mixed = value.bytes().any(|b| b.is_ascii_lowercase()) && value.bytes().any(|b| b.is_ascii_uppercase());
            if value.len() == 40 && mixed && !is_filler(value) {
                found.push(Match { at: at + name.len() + start, kind: "AWS secret key", secret: value.to_owned(), prefix: "", sure: true });
            }
        }
    }
}

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    ID.find(text, found);
    secret_keys(text, found);
}

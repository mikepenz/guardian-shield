//! GitLab: personal and project tokens, deploy tokens and runner tokens.

use super::{Match, Token, is_url_safe};

const TOKEN: Token = Token {
    kind: "GitLab token",
    prefixes: &["glpat-", "gldt-", "glrt-"],
    // Newer ones have parts with dots.
    body: |b| is_url_safe(b) || b == b'.',
    judge: |random| (random.trim_end_matches('.').len() >= 20).then_some(true),
};

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

//! Anthropic.

use super::{Match, Token, is_url_safe};

const TOKEN: Token = Token { kind: "Anthropic key", prefixes: &["sk-ant-"], body: is_url_safe, judge: |random| (random.len() >= 40).then_some(true) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

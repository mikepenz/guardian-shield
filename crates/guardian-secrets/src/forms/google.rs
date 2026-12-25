//! Google API keys. Many are meant to be public, as in web pages and mobile apps, so they only warn.

use super::{Match, Token, is_url_safe};

const TOKEN: Token = Token { kind: "Google API key", prefixes: &["AIza"], body: is_url_safe, judge: |random| (random.len() == 35).then_some(false) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

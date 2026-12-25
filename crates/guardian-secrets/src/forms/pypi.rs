//! PyPI and its test site. The start of a token names the site it is for.

use super::{Match, Token, is_url_safe};

const TOKEN: Token = Token { kind: "PyPI token", prefixes: &["pypi-AgE"], body: is_url_safe, judge: |random| (random.len() >= 50).then_some(true) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

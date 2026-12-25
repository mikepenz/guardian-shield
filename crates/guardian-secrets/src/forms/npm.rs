//! npm. Its tokens carry the same kind of checksum as those of GitHub.

use super::{Match, Token, github::has_checksum, is_alphanumeric};

const TOKEN: Token = Token { kind: "npm token", prefixes: &["npm_"], body: is_alphanumeric, judge: |random| (random.len() == 36).then(|| has_checksum(random)) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

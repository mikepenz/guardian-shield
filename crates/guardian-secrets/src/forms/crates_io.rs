//! crates.io: `cio` and 32 random characters.

use super::{Match, Token, is_alphanumeric};

const TOKEN: Token = Token {
    kind: "crates.io token",
    prefixes: &["cio"],
    body: is_alphanumeric,
    // The start is short, so it has to look random too: not a long name that happens to begin like this.
    judge: |random| {
        let has = |f: fn(&u8) -> bool| random.bytes().any(|b| f(&b));
        (random.len() == 32 && has(u8::is_ascii_digit) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase)).then_some(true)
    },
};

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    TOKEN.find(text, found);
}

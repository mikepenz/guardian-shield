//! crates.io: `cio` and 32 random characters. Those for publishing from a build server end in a check character.

use super::*;

const KIND: &str = "crates.io token";

/// Whether the last character is the one that the 31 before it call for.
fn has_check(rest: &str) -> bool {
    const DIGITS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let Some((check, body)) = rest.as_bytes().split_last() else { return false };
    *check == DIGITS[usize::from(body.iter().fold(0, |sum, b| sum ^ b)) % DIGITS.len()]
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "crates.io",
    &[
        // The start is short, so it has to look random too: not a long name that happens to begin like this.
        Form::token(KIND, &["cio"], is_alphanumeric, |t| sure(t.rest.len() == 32 && random(t.rest))),
        Form::token(KIND, &["cio_tp_"], is_alphanumeric, |t| (t.rest.len() == 32).then(|| has_check(t.rest))),
    ],
);

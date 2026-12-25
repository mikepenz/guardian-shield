//! GitHub. Tokens of 36 characters after the start end in a checksum of the first 30, which tells a real one from text
//! that only looks alike.

use super::*;

const KIND: &str = "GitHub token";

/// Whether the last 6 characters are the CRC-32 of those before, written in base 62 with digits, then capitals.
pub(super) fn has_checksum(random: &str) -> bool {
    const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    random.split_at_checked(30).is_some_and(|(body, checksum)| written(crc32(body.bytes()), DIGITS, 6) == checksum)
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "GitHub",
    &[
        // Without the right checksum it is only warned about.
        Form::token(KIND, &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"], is_alphanumeric, |t| {
            (t.rest.len() == 36).then(|| has_checksum(t.rest))
        }),
        Form::token(KIND, &["github_pat_"], is_url_safe, |t| sure(long(t.rest, 80))),
        // The long form of the tokens of apps and workflows, which holds signed data.
        Form::token(KIND, &["ghs_"], |b| is_url_safe(b) || b == b'.', |t| sure(t.rest.len() >= 100 && t.rest.matches('.').count() >= 2)),
    ],
);

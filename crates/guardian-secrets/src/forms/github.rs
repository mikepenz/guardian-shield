//! GitHub. Tokens of 36 characters after the prefix end in a checksum of the first 30, which tells a real one from text
//! that only looks alike.

use super::{Match, Token, is_alphanumeric, is_url_safe};

const KIND: &str = "GitHub token";

/// Whether the last 6 characters are the CRC-32 of those before, written in base 62 with digits, then capitals.
pub(super) fn has_checksum(random: &str) -> bool {
    const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let Some((body, checksum)) = random.split_at_checked(30) else { return false };
    let mut crc = u32::MAX;
    for &byte in body.as_bytes() {
        crc ^= u32::from(byte);
        (0..8).for_each(|_| crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg()));
    }
    let mut left = !crc;
    let mut written = [b'0'; 6];
    for slot in written.iter_mut().rev() {
        *slot = DIGITS[(left % 62) as usize];
        left /= 62;
    }
    written == checksum.as_bytes()
}

const CLASSIC: Token = Token {
    kind: KIND,
    prefixes: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
    body: is_alphanumeric,
    // Without the right checksum it is only warned about.
    judge: |random| (random.len() == 36).then(|| has_checksum(random)),
};

const FINE_GRAINED: Token = Token { kind: KIND, prefixes: &["github_pat_"], body: is_url_safe, judge: |random| (random.len() >= 80).then_some(true) };

/// The long form of the tokens of apps and workflows, which holds signed data.
const INSTALLATION: Token = Token {
    kind: KIND,
    prefixes: &["ghs_"],
    body: |b| is_url_safe(b) || b == b'.',
    judge: |random| (random.len() >= 100 && random.matches('.').count() >= 2).then_some(true),
};

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    [CLASSIC, FINE_GRAINED, INSTALLATION].iter().for_each(|t| t.find(text, found));
}

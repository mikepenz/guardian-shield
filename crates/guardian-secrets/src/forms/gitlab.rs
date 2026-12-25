//! GitLab. Newer tokens can carry routing data and end in a checksum of everything before it.

use super::*;

const KIND: &str = "GitLab token";

/// For a token that ends in a length of 2 and a CRC-32 of 7 in base 36, after a dot: whether the checksum is right.
fn checksum(t: &Token) -> Option<bool> {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let rest = t.rest.trim_end_matches('.');
    let tail = rest.rsplit_once('.')?.1;
    (rest.len() >= 36 && tail.len() == 9 && tail.bytes().all(|b| DIGITS.contains(&b))).then(|| {
        let (body, sum) = rest.split_at(rest.len() - 7);
        written(crc32(t.start.bytes().chain(body.bytes())), DIGITS, 7) == sum
    })
}

/// Random, not a name in code that happens to start the same way: a digit, or both cases.
fn no_name(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit()) || (s.bytes().any(|b| b.is_ascii_uppercase()) && s.bytes().any(|b| b.is_ascii_lowercase()))
}

/// A wrong checksum may come from a start that a server chose itself, so it only warns.
fn judge(t: &Token) -> Option<bool> {
    checksum(t).or_else(|| sure(t.rest.split('.').next().is_some_and(|first| first.len() >= 20 && no_name(first))))
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "GitLab",
    &[
        Form::token(
            KIND,
            &[
                "glpat-",
                "gloas-",
                "gldt-",
                "glrt-",
                "glrtr-",
                "glcbt-",
                "gljsrt-",
                "glptt-",
                "glft-",
                "glimt-",
                "glagent-",
                "glwt-",
                "glsoat-",
                "glhcat-",
                "GR1348941",
            ],
            |b| is_url_safe(b) || b == b'.',
            judge,
        ),
        // Meant to be handed to clients of feature flags.
        Form::token(KIND, &["glffct-"], is_url_safe, |t| warn(t.rest.len() >= 20)),
    ],
);

//! Atlassian, with Bitbucket.

use super::*;

const KIND: &str = "Atlassian token";

fn is_part(b: u8) -> bool {
    is_url_safe(b) || b == b'='
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Atlassian",
    &[
        Form::token(KIND, &["ATCTT3xFfG"], is_part, |t| sure(long(t.rest, 40))),
        Form::token(KIND, &["ATATT3"], is_part, |t| sure(long(t.rest, 100))),
        // Four capitals also turn up inside encoded data, so this one only warns.
        Form::token(KIND, &["ATBB"], |b| is_part(b) || b == b'.', |t| warn(t.rest.len() >= 28 && random(t.rest))),
        Form::token(KIND, &["BBDC-"], is_base64, |t| sure(long(t.rest, 32))),
    ],
);

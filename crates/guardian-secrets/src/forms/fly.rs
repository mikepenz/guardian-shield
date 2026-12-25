//! Fly.io.

use super::*;

const KIND: &str = "Fly.io token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Fly.io",
    &[
        Form::token(KIND, &["fm1a_", "fm1r_", "fm2_"], |b| is_base64(b) || b == b'_' || b == b'-', |t| sure(long(t.rest, 100))),
        Form::token(KIND, &["fo1_"], is_url_safe, |t| sure(t.rest.len() >= 40 && random(t.rest))),
    ],
);

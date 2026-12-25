//! Resend: `re_`, 8 characters, `_` and 24.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Resend",
    &[Form::token(
        "Resend key",
        &["re_"],
        |b| is_alphanumeric(b) || b == b'_',
        |t| sure(parts(t.rest, '_', &[8, 24]) && random(t.rest) && t.alone()),
    )],
);

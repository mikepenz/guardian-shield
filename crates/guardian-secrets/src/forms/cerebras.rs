//! Cerebras.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Cerebras",
    &[Form::token(
        "Cerebras key",
        &["csk-"],
        |b| b.is_ascii_lowercase() || b.is_ascii_digit(),
        |t| sure(t.rest.len() == 48 && mixed(t.rest) && t.alone()),
    )],
);

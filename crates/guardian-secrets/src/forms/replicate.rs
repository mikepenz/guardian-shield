//! Replicate.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Replicate",
    &[Form::token("Replicate token", &["r8_"], is_alphanumeric, |t| sure(t.rest.len() == 37 && random(t.rest) && t.alone()))],
);

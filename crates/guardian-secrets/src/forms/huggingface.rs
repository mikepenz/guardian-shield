//! Hugging Face.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Hugging Face",
    &[Form::token("Hugging Face token", &["hf_", "api_org_"], is_alphanumeric, |t| {
        let cases = t.rest.bytes().any(|b| b.is_ascii_uppercase()) && t.rest.bytes().any(|b| b.is_ascii_lowercase());
        sure(t.rest.len() == 34 && cases && t.alone())
    })],
);

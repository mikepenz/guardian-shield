//! Hugging Face.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Hugging Face",
    &[
        Form::token("Hugging Face token", &["hf_", "api_org_"], is_alphanumeric, |t| {
            let cases = t.rest.bytes().any(|b| b.is_ascii_uppercase()) && t.rest.bytes().any(|b| b.is_ascii_lowercase());
            sure(t.rest.len() == 34 && cases && t.alone())
        }),
        // Of a sign-in through OAuth. Its length is not set down, so it only warns.
        Form::token("Hugging Face OAuth token", &["hf_oauth_"], is_url_safe, |t| warn(t.rest.len() >= 30 && random(t.rest))),
    ],
);

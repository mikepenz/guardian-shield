//! ElevenLabs.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "ElevenLabs",
    &[Form::token("ElevenLabs key", &["sk_"], is_alphanumeric, |t| {
        sure(t.rest.len() == 48 && t.rest.bytes().all(is_hex) && mixed(t.rest) && t.alone())
    })],
);

//! Netlify.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Netlify",
    &[Form::token("Netlify token", &["nfp_", "nfc_", "nfo_", "nfu_", "nfb_"], is_alphanumeric, |t| {
        sure(t.rest.len() >= 36 && random(t.rest))
    })],
);

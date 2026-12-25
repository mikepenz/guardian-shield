//! HashiCorp Vault. Most tokens have some 90 characters; a short one only warns.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "HashiCorp Vault",
    &[Form::token("Vault token", &["hvs.", "hvb.", "hvr."], is_url_safe, |t| {
        (long(t.rest, 24) && t.alone()).then_some(t.rest.len() >= 60)
    })],
);

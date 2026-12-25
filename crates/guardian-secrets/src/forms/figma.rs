//! Figma.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Figma",
    &[Form::token("Figma token", &["figd_", "figp_", "figu_", "figo_"], is_url_safe, |t| sure(t.rest.len() >= 38 && random(t.rest)))],
);

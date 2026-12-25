//! Vercel.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Vercel",
    &[Form::token("Vercel token", &["vcp_", "vci_", "vca_", "vcr_", "vck_"], is_url_safe, |t| sure(t.rest.len() >= 40 && random(t.rest)))],
);

//! Shopify.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Shopify",
    &[Form::token("Shopify token", &["shpat_", "shpca_", "shppa_", "shpss_"], is_hex, |t| sure(long(t.rest, 32)))],
);

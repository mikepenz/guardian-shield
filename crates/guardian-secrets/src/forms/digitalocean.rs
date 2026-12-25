//! DigitalOcean.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "DigitalOcean",
    &[Form::token("DigitalOcean token", &["dop_v1_", "doo_v1_", "dor_v1_"], is_hex, |t| sure(long(t.rest, 64)))],
);

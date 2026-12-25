//! Postman.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Postman",
    &[Form::token("Postman key", &["PMAK-"], |b| is_hex(b) || b == b'-', |t| sure(parts(t.rest, '-', &[24, 34])))],
);

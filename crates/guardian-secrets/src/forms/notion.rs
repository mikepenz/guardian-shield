//! Notion: `ntn_`, a number, and letters and digits.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Notion",
    &[Form::token("Notion token", &["ntn_"], is_alphanumeric, |t| sure(long(t.rest, 40) && t.rest.bytes().take(9).all(is_digit)))],
);

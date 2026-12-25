//! Databricks: `dapi` and 32 hex digits, maybe with a `-` and a number.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Databricks",
    &[Form::token(
        "Databricks token",
        &["dapi"],
        |b| is_hex(b) || b == b'-',
        |t| {
            let key = t.rest.split('-').next().unwrap_or_default();
            sure(key.len() == 32 && mixed(key) && t.alone())
        },
    )],
);

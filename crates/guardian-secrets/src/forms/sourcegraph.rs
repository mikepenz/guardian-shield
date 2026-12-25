//! Sourcegraph: `sgp_`, maybe the id of an instance, and 40 hex digits.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Sourcegraph",
    &[Form::token(
        "Sourcegraph token",
        &["sgp_"],
        |b| is_alphanumeric(b) || b == b'_',
        |t| sure(t.rest.rsplit('_').next().is_some_and(|key| key.len() == 40 && key.bytes().all(is_hex) && mixed(key))),
    )],
);

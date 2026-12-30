//! Baseten. It says how its keys start and no more, so they only warn.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::warns(
    "Baseten",
    &[Form::token(
        "Baseten key",
        &["b10_"],
        |b| is_alphanumeric(b) || b == b'.',
        |t| warn(long(t.rest, 32) && random(t.rest) && t.alone()),
    )],
);

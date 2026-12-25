//! JetBrains Marketplace and Hub. Only the start is set down.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::warns(
    "JetBrains",
    &[Form::token(
        "JetBrains token",
        &["perm:"],
        |b| is_base64(b) || b == b'.' || b == b'-' || b == b'_',
        |t| warn(long(t.rest, 40) && t.rest.matches('.').count() >= 2 && t.alone()),
    )],
);

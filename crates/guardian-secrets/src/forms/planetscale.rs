//! PlanetScale.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "PlanetScale",
    &[Form::token(
        "PlanetScale token",
        &["pscale_tkn_", "pscale_pw_", "pscale_oauth_"],
        |b| is_url_safe(b) || b == b'.' || b == b'=',
        |t| sure(long(t.rest, 32)),
    )],
);

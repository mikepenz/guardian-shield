//! Doppler. Service tokens can name an environment before their random part.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Doppler",
    &[Form::token(
        "Doppler token",
        &["dp.ct.", "dp.pt.", "dp.st.", "dp.sa.", "dp.said.", "dp.scim.", "dp.audit."],
        |b| is_url_safe(b) || b == b'.',
        |t| sure(t.rest.trim_end_matches('.').rsplit('.').next().is_some_and(|key| long(key, 40))),
    )],
);

//! Sentry. The address that an app sends its errors to is public and left alone.

use super::*;

const KIND: &str = "Sentry token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Sentry",
    &[
        Form::token(KIND, &["sntryu_"], is_hex, |t| sure(long(t.rest, 64))),
        // Signed data, `_` and the secret.
        Form::token(
            KIND,
            &["sntrys_", "sntrym_", "sntryc_"],
            |b| is_base64(b) || b == b'_' || b == b'-',
            |t| sure(t.rest.rsplit_once('_').is_some_and(|(data, secret)| data.len() >= 16 && long(secret, 43))),
        ),
        Form::token(KIND, &["sntryh_", "sntrya_", "sntryi_"], is_hex, |t| sure(long(t.rest, 43))),
    ],
);

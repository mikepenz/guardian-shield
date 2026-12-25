//! New Relic. Keys for browsers are public.

use super::*;

const KIND: &str = "New Relic key";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "New Relic",
    &[
        Form::token(KIND, &["NRAK-"], is_alphanumeric, |t| sure(t.rest.len() == 27 && mixed(t.rest))),
        Form::token(KIND, &["NRII-"], is_url_safe, |t| sure(t.rest.len() == 32 && mixed(t.rest))),
    ],
);

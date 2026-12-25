//! Neon. `napi_` also starts many names in code, so only 64 random characters count.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Neon", &[Form::token("Neon key", &["napi_"], is_alphanumeric, |t| sure(t.rest.len() == 64 && random(t.rest)))]);

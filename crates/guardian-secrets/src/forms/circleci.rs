//! CircleCI.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("CircleCI", &[Form::token("CircleCI token", &["CCIPAT_"], is_url_safe, |t| sure(long(t.rest, 50)))]);

//! Heroku.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Heroku", &[Form::token("Heroku token", &["HRKU-"], is_url_safe, |t| sure(long(t.rest, 40)))]);

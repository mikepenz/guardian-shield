//! Square.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Square", &[Form::token("Square token", &["sq0atp-", "sq0csp-"], is_url_safe, |t| sure(long(t.rest, 22)))]);

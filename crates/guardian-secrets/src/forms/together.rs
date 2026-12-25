//! Together AI.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Together AI", &[Form::token("Together AI key", &["tgp_v1_"], is_url_safe, |t| sure(long(t.rest, 40)))]);

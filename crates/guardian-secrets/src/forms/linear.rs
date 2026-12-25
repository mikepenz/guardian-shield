//! Linear.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Linear", &[Form::token("Linear key", &["lin_api_"], is_alphanumeric, |t| sure(long(t.rest, 40)))]);

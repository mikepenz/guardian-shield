//! E2B.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("E2B", &[Form::token("E2B key", &["e2b_"], is_hex, |t| sure(t.rest.len() == 40 && mixed(t.rest)))]);

//! Pulumi.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Pulumi", &[Form::token("Pulumi token", &["pul-"], is_hex, |t| sure(t.rest.len() == 40 && mixed(t.rest) && t.alone()))]);

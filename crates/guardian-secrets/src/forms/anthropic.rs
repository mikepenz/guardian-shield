//! Anthropic.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Anthropic", &[Form::token("Anthropic key", &["sk-ant-"], is_url_safe, |t| sure(t.rest.len() >= 40))]);

//! Tavily.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Tavily", &[Form::token("Tavily key", &["tvly-"], is_url_safe, |t| sure(long(t.rest, 32)))]);

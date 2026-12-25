//! Perplexity.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Perplexity", &[Form::token("Perplexity key", &["pplx-"], is_alphanumeric, |t| sure(long(t.rest, 48)))]);

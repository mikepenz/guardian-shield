//! OpenRouter.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("OpenRouter", &[Form::token("OpenRouter key", &["sk-or-v1-"], is_hex, |t| sure(long(t.rest, 64)))]);

//! Groq.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Groq", &[Form::token("Groq key", &["gsk_"], is_alphanumeric, |t| sure(t.rest.len() >= 48 && random(t.rest)))]);

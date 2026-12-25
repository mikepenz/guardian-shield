//! xAI.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops("xAI", &[Form::token("xAI key", &["xai-"], is_url_safe, |t| sure(long(t.rest, 70)))]);

//! Pinecone.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Pinecone", &[Form::token("Pinecone key", &["pcsk_"], is_url_safe, |t| sure(long(t.rest, 60)))]);

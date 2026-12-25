//! Contentful: tokens for managing. Those that only read what is published are left alone.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Contentful", &[Form::token("Contentful token", &["CFPAT-"], is_url_safe, |t| sure(long(t.rest, 40)))]);

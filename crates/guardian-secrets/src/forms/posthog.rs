//! PostHog. Keys of projects, `phc_`, are public.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("PostHog", &[Form::token("PostHog key", &["phx_"], is_url_safe, |t| sure(t.rest.len() >= 40 && random(t.rest)))]);

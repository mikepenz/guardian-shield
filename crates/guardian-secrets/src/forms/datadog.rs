//! Datadog: its newer tokens. The older keys have no form of their own.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Datadog", &[Form::token("Datadog token", &["ddpat_", "ddsat_", "ddapp_"], is_url_safe, |t| sure(long(t.rest, 40)))]);

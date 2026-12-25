//! Buildkite.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Buildkite", &[Form::token("Buildkite token", &["bkua_", "bkaa_"], is_url_safe, |t| sure(long(t.rest, 40)))]);

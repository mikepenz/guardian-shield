//! NVIDIA.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("NVIDIA", &[Form::token("NVIDIA key", &["nvapi-"], is_url_safe, |t| sure(long(t.rest, 60)))]);

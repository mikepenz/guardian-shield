//! Docker Hub.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Docker Hub", &[Form::token("Docker Hub token", &["dckr_pat_", "dckr_oat_"], is_url_safe, |t| sure(long(t.rest, 27)))]);

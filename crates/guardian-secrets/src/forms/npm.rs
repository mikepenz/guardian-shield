//! npm. Its tokens carry the same kind of checksum as those of GitHub.

use super::{github::has_checksum, *};

pub(super) const ISSUER: Issuer =
    Issuer::stops("npm", &[Form::token("npm token", &["npm_"], is_alphanumeric, |t| (t.rest.len() == 36).then(|| has_checksum(t.rest)))]);

//! PyPI and its test site. The start of a token names the site it is for.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("PyPI", &[Form::token("PyPI token", &["pypi-"], is_url_safe, |t| sure(t.rest.starts_with("AgE") && t.rest.len() >= 53))]);

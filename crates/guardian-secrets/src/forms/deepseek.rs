//! DeepSeek. Others use the same form, so it only warns.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::warns(
    "DeepSeek",
    &[Form::token("DeepSeek key", &["sk-"], is_url_safe, |t| warn(t.rest.len() == 32 && t.rest.bytes().all(is_hex) && mixed(t.rest)))],
);

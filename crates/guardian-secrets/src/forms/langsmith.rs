//! LangSmith.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "LangSmith",
    &[Form::token(
        "LangSmith key",
        &["lsv2_pt_", "lsv2_sk_"],
        |b| is_hex(b) || b == b'_',
        |t| sure(parts(t.rest, '_', &[32, 10]) && mixed(t.rest)),
    )],
);

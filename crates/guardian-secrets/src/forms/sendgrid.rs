//! SendGrid: `SG.`, 22 characters, a dot and 43.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "SendGrid",
    &[Form::token(
        "SendGrid key",
        &["SG."],
        |b| is_url_safe(b) || b == b'.',
        |t| sure(parts(t.rest.trim_end_matches('.'), '.', &[22, 43])),
    )],
);

//! NuGet: `oy2` and small letters and the digits 2 to 7.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "NuGet",
    &[Form::token(
        "NuGet key",
        &["oy2"],
        |b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b),
        |t| sure(t.rest.len() == 43 && mixed(t.rest) && t.alone()),
    )],
);

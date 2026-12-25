//! Render. The start is a common word in code and only others set down the length, so it only warns.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::warns(
    "Render",
    &[Form::token("Render key", &["rnd_"], is_alphanumeric, |t| warn(t.rest.len() == 28 && random(t.rest) && t.alone()))],
);

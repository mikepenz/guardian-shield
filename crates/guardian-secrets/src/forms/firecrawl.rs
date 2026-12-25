//! Firecrawl. The start is too short to be sure.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::warns(
    "Firecrawl",
    &[Form::token("Firecrawl key", &["fc-"], is_url_safe, |t| {
        warn(t.rest.len() == 32 && t.rest.bytes().all(is_hex) && mixed(t.rest) && t.alone())
    })],
);

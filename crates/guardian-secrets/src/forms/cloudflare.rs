//! Cloudflare.

use super::*;

const KIND: &str = "Cloudflare token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Cloudflare",
    &[
        Form::token(KIND, &["cfk_", "cfut_", "cfat_"], is_alphanumeric, |t| sure(long(t.rest, 40))),
        Form::token(KIND, &["cfoat_", "cfast_"], is_url_safe, |t| sure(long(t.rest, 40))),
        Form::token("Cloudflare origin key", &["v1.0-"], |b| is_hex(b) || b == b'-', |t| sure(parts(t.rest, '-', &[24, 146]))),
    ],
);

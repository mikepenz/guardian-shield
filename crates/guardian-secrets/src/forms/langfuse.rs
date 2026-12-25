//! Langfuse. The keys that start `pk-lf-` are public.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Langfuse",
    &[Form::token("Langfuse key", &["sk-lf-"], |b| is_hex(b) || b == b'-', |t| sure(parts(t.rest, '-', &[8, 4, 4, 4, 12])))],
);

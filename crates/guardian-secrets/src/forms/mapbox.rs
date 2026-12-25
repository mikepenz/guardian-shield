//! Mapbox: secret and temporary tokens. Those that start `pk.` are public.

use super::*;

fn is_part(b: u8) -> bool {
    is_url_safe(b) || b == b'.'
}

fn signed(rest: &str) -> bool {
    rest.trim_end_matches('.').split_once('.').is_some_and(|(data, sign)| data.len() >= 16 && sign.len() == 22)
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Mapbox",
    &[
        Form::token("Mapbox secret token", &["sk.eyJ1"], is_part, |t| sure(signed(t.rest))),
        Form::token("Mapbox temporary token", &["tk.eyJ1"], is_part, |t| warn(signed(t.rest))),
    ],
);

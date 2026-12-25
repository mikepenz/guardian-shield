//! Plaid. Only the tokens of the real service reach the accounts of people.

use super::*;

fn is_part(b: u8) -> bool {
    is_hex(b) || b == b'-'
}

fn is_id(rest: &str) -> bool {
    parts(rest, '-', &[8, 4, 4, 4, 12])
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Plaid",
    &[
        Form::token("Plaid token", &["access-production-"], is_part, |t| sure(is_id(t.rest))),
        Form::token("Plaid test token", &["access-sandbox-", "access-development-"], is_part, |t| warn(is_id(t.rest))),
    ],
);

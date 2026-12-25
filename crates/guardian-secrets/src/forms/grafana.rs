//! Grafana. Tokens of service accounts end in a checksum of everything before it.

use super::*;

const KIND: &str = "Grafana token";

/// `secret_checksum`, the checksum being the CRC-32 as hex of its bytes, lowest first.
fn service_account(t: &Token) -> Option<bool> {
    let (secret, sum) = t.rest.split_once('_')?;
    let right = u32::from_str_radix(sum, 16).is_ok_and(|n| n.swap_bytes() == crc32(t.start.bytes().chain(secret.bytes())));
    (secret.len() == 32 && sum.len() == 8).then_some(right)
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Grafana",
    &[
        Form::token(KIND, &["glsa_"], |b| is_alphanumeric(b) || b == b'_', service_account),
        // Keys of the hosted service and older ones, both JSON in base64.
        Form::token(KIND, &["glc_eyJ", "eyJrIjoi"], is_base64, |t| sure(long(t.rest, 40))),
    ],
);

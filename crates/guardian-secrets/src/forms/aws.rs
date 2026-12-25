//! AWS: the id of an access key, the secret key where a line says that it is one, and the keys of Bedrock.

use super::*;

const KIND: &str = "AWS access key";

/// The secret key has no form of its own, so only the name before it gives it away.
fn secret_key(text: &str, at: usize, name: &'static str) -> Option<Found> {
    let (at, value) = after_name(text, at + name.len(), |b| is_alphanumeric(b) || b == b'/' || b == b'+');
    let mixed = value.bytes().any(|b| b.is_ascii_lowercase()) && value.bytes().any(|b| b.is_ascii_uppercase());
    (value.len() == 40 && mixed && !is_filler(value)).then(|| Found { at, secret: value.to_owned(), prefix: "", sure: true })
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "AWS",
    &[
        Form::token(KIND, &["AKIA", "ASIA"], is_alphanumeric, |t| {
            sure(t.rest.len() == 16 && !t.rest.bytes().any(|b| b.is_ascii_lowercase()))
        }),
        Form::around(
            "AWS secret key",
            &["secret_access_key", "SECRET_ACCESS_KEY", "SecretAccessKey", "secretAccessKey", "secretaccesskey"],
            secret_key,
        ),
        Form::token("AWS Bedrock key", &["ABSK"], is_base64, |t| sure(t.rest.len() >= 100 && random(t.rest))),
        Form::token("AWS Bedrock key", &["bedrock-api-key-"], is_base64, |t| sure(long(t.rest, 100))),
    ],
);

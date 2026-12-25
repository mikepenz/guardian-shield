//! Azure. Its newer keys carry a fixed signature in the middle, with a fixed number of characters around it.

use super::*;

const KEY: &str = "Azure key";

fn key(at: usize, secret: &str) -> Option<Found> {
    (mixed(secret) && !is_filler(secret)).then(|| Found { at, secret: secret.to_owned(), prefix: "", sure: true })
}

/// Base64 without the `=` that ends it.
fn is_part(b: u8) -> bool {
    is_alphanumeric(b) || b == b'+' || b == b'/'
}

/// A key with `before` characters ahead of the signature, ending in the way that `ends` accepts.
fn signed(text: &str, at: usize, mark: &str, before: usize, body: fn(u8) -> bool, ends: fn(&[u8]) -> Option<usize>) -> Option<Found> {
    if behind(text, at, body).len() != before {
        return None;
    }
    let length = ends(text.as_bytes().get(at + mark.len()..)?)?;
    key(at - before, text.get(at - before..at + mark.len() + length)?)
}

fn run(part: &[u8]) -> bool {
    part.iter().all(|&b| is_url_safe(b) || b == b'+' || b == b'/')
}

/// 88 characters in all: 5 more, one of `AQgw`, `==`.
fn long_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    signed(text, at, mark, 76, is_part, |a| (run(a.get(..5)?) && b"AQgw".contains(a.get(5)?) && a.get(6..8)? == b"==").then_some(8))
}

/// 44 characters in all: one of `A` to `P`, 5 more, `=`.
fn short_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    signed(text, at, mark, 33, is_part, |a| ((b'A'..=b'P').contains(a.first()?) && run(a.get(1..6)?) && *a.get(6)? == b'=').then_some(7))
}

fn functions_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    signed(text, at, mark, 44, is_url_safe, |a| (run(a.get(..5)?) && b"AQgw".contains(a.get(5)?) && a.get(6..8)? == b"==").then_some(8))
}

fn search_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    signed(text, at, mark, 42, is_part, |a| ((b'A'..=b'D').contains(a.first()?) && run(a.get(1..6)?)).then_some(6))
}

/// The annotated keys of many services: 52, the signature, and more, 84 to 88 in all.
fn annotated(text: &str, at: usize, _: &'static str) -> Option<Found> {
    if behind(text, at, is_alphanumeric).len() != 52 {
        return None;
    }
    let whole = ahead(text, at - 52, is_base64);
    (84..=88).contains(&whole.len()).then(|| key(at - 52, whole)).flatten()
}

fn is_entra(b: u8) -> bool {
    is_url_safe(b) || b == b'.' || b == b'~'
}

/// The secret of an app: 37 to 40 characters with `7Q~` or `8Q~` after the first three.
fn entra(text: &str, at: usize, _: &'static str) -> Option<Found> {
    if behind(text, at, is_entra).len() != 3 || !begins(text, at - 3) {
        return None;
    }
    let secret = ahead(text, at - 3, is_entra).trim_end_matches('.');
    ((37..=40).contains(&secret.len()) && random(secret) && !is_filler(secret)).then(|| Found {
        at: at - 3,
        secret: secret.to_owned(),
        prefix: "",
        sure: true,
    })
}

/// The key after `AccountKey=`: 86 characters and `==`.
fn account_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let value = ahead(text, at + mark.len(), is_base64);
    (value.len() == 88 && value.ends_with("==")).then(|| key(at + mark.len(), value)).flatten()
}

/// The key in the connection string of a service, which names an endpoint too.
fn connection_string(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let line = line(text, at);
    let of_azure = if mark == "Secret=" { line.contains("azconfig.io") } else { line.contains("Endpoint=") };
    let value = ahead(text, at + mark.len(), is_base64);
    (of_azure && value.len() >= 40).then(|| key(at + mark.len(), value)).flatten()
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Azure",
    &[
        Form::around(KEY, &["+ASt", "ACDb", "+ABa", "+AMC", "APIM"], long_key),
        Form::around(KEY, &["+ASb", "+AEh", "+ARm", "AIoT", "AzCa", "AZEG"], short_key),
        Form::around(KEY, &["AzFu"], functions_key),
        Form::around(KEY, &["AzSe", "+ACR"], search_key),
        Form::around(KEY, &["JQQJ9"], annotated),
        Form::around("Azure client secret", &["7Q~", "8Q~"], entra),
        Form::around(KEY, &["AccountKey="], account_key),
        Form::around(KEY, &["SharedAccessKey=", "Secret="], connection_string),
    ],
);

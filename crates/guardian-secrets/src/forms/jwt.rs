//! JSON web tokens: signed data that often lets its holder in until it runs out. Many are examples, so it only warns.

use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;

pub(super) struct Jwt<'a> {
    pub whole: &'a str,
    pub claims: Value,
}

impl Jwt<'_> {
    pub fn expired(&self) -> bool {
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
        self.claims["exp"].as_u64().is_some_and(|end| end < now)
    }
}

/// The token that starts here, if its two first parts are JSON and a signature follows.
pub(super) fn read(text: &str, at: usize) -> Option<Jwt<'_>> {
    if !begins(text, at) {
        return None;
    }
    let whole = ahead(text, at, |b| is_url_safe(b) || b == b'.').trim_end_matches('.');
    let mut split = whole.split('.');
    let (header, claims, signature) = (split.next()?, split.next()?, split.next()?);
    let json = |part: &str| serde_json::from_slice::<Value>(&URL_SAFE_NO_PAD.decode(part).ok()?).ok();
    let real = split.next().is_none() && signature.len() >= 20 && !is_filler(signature) && json(header)?["alg"].is_string();
    real.then(|| json(claims)).flatten().map(|claims| Jwt { whole, claims })
}

fn open(text: &str, at: usize, _: &'static str) -> Option<Found> {
    let token = read(text, at)?;
    // Public keys of a service, and ones that have run out, let nobody in.
    let harmless = token.claims["role"] == "anon" || token.expired();
    (!harmless).then(|| Found { at, secret: token.whole.to_owned(), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns("", &[Form::around("signed web token", &["eyJ"], open)]);

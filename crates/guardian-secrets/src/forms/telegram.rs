//! Telegram bots: a number, `:` and 35 characters, which usually start `AA`.

use super::*;

fn token(text: &str, at: usize, _: &'static str) -> Option<Found> {
    let number = behind(text, at, is_digit);
    let start = at - number.len();
    // In the address of the service it follows the word `bot`.
    let stands = begins(text, start) || text[..start].ends_with("bot");
    let key = ahead(text, at + 1, is_url_safe);
    let shaped = (8..=10).contains(&number.len()) && stands && key.len() == 35 && random(key) && !is_filler(key);
    shaped.then(|| Found { at: start, secret: format!("{number}:{key}"), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns("Telegram", &[Form::around("Telegram bot token", &[":AA"], token)]);

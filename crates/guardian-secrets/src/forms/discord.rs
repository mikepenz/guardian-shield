//! Discord: the addresses that post into a channel. Tokens of bots have no fixed start.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Discord",
    &[Form::token(
        "Discord webhook",
        &["discord.com/api/webhooks/", "discordapp.com/api/webhooks/"],
        |b| is_url_safe(b) || b == b'/',
        |t| sure(t.rest.split_once('/').is_some_and(|(id, key)| id.len() >= 17 && id.bytes().all(is_digit) && long(key, 60))),
    )],
);

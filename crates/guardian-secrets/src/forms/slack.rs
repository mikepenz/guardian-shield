//! Slack: tokens of bots, users and apps, and the addresses that post into a channel.

use super::*;

const KIND: &str = "Slack token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Slack",
    &[
        // Real ones carry the long number of a workspace or app.
        Form::token(KIND, &["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", "xoxc-", "xapp-", "xwfp-"], is_url_safe, |t| {
            sure(t.rest.len() >= 30 && t.rest.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() >= 9))
        }),
        // Tokens that rotate, and what renews them.
        Form::token(KIND, &["xoxe.xoxb-", "xoxe.xoxp-", "xoxe.xapp-", "xoxe-"], is_url_safe, |t| sure(long(t.rest, 60))),
        // The cookie of a browser session, as an address writes it.
        Form::token(KIND, &["xoxd-"], |b| is_url_safe(b) || b == b'%', |t| sure(long(t.rest, 60))),
        Form::token(
            "Slack webhook",
            &["hooks.slack.com/services/T", "hooks.slack.com/workflows/", "hooks.slack.com/triggers/"],
            |b| is_alphanumeric(b) || b == b'/',
            |t| sure(t.rest.len() >= 30 && t.rest.matches('/').count() >= 2),
        ),
    ],
);

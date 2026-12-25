//! Slack: tokens of bots, users and apps, and the addresses that post into a channel.

use super::{Match, Token, is_url_safe};

const TOKEN: Token = Token {
    kind: "Slack token",
    prefixes: &["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", "xapp-"],
    body: is_url_safe,
    // Real ones carry the long number of a workspace or app.
    judge: |random| (random.len() >= 30 && random.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() >= 9)).then_some(true),
};

const WEBHOOK: Token = Token {
    kind: "Slack webhook",
    prefixes: &["hooks.slack.com/services/T"],
    body: |b| b.is_ascii_alphanumeric() || b == b'/',
    judge: |random| (random.len() >= 30 && random.matches('/').count() >= 2).then_some(true),
};

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    [TOKEN, WEBHOOK].iter().for_each(|t| t.find(text, found));
}

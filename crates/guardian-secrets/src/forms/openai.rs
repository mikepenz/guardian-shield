//! OpenAI.

use super::{Match, Token, is_url_safe};

const KIND: &str = "OpenAI key";
const TOKEN: Token = Token { kind: KIND, prefixes: &["sk-proj-", "sk-svcacct-", "sk-admin-"], body: is_url_safe, judge: |random| (random.len() >= 40).then_some(true) };
/// Older keys have only `sk-`, and the name of the company written in base64 inside.
const OLDER: Token = Token { kind: KIND, prefixes: &["sk-"], body: is_url_safe, judge: |random| (random.len() >= 40 && random.contains("T3BlbkFJ")).then_some(true) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    [TOKEN, OLDER].iter().for_each(|t| t.find(text, found));
}

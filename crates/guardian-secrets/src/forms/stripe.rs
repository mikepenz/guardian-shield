//! Stripe. Test keys move no money and are often shown in documentation, so they only warn.

use super::{Match, Token, is_alphanumeric};

fn long(random: &str) -> bool {
    random.len() >= 24
}

const LIVE: Token = Token { kind: "Stripe key", prefixes: &["sk_live_", "rk_live_"], body: is_alphanumeric, judge: |random| long(random).then_some(true) };
const TEST: Token = Token { kind: "Stripe test key", prefixes: &["sk_test_", "rk_test_"], body: is_alphanumeric, judge: |random| long(random).then_some(false) };

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    [LIVE, TEST].iter().for_each(|t| t.find(text, found));
}

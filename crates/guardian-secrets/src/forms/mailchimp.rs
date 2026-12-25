//! Mailchimp: 32 hex digits, `-us` and the number of a data centre.

use super::*;

fn key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let key = behind(text, at, is_alphanumeric);
    let centre = ahead(text, at + mark.len(), is_alphanumeric);
    let start = at - key.len();
    let shaped = key.len() == 32
        && key.bytes().all(is_hex)
        && mixed(key)
        && !is_filler(key)
        && (1..=2).contains(&centre.len())
        && centre.bytes().all(is_digit);
    (shaped && begins(text, start)).then(|| Found { at: start, secret: format!("{key}{mark}{centre}"), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns("Mailchimp", &[Form::around("Mailchimp key", &["-us"], key)]);

//! Mailgun: `key-` and 32 hex digits, on a line that names the service.

use super::*;

fn key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let rest = ahead(text, at + mark.len(), is_alphanumeric);
    let stands = begins(text, at) && !matches!(text.as_bytes()[..at].last(), Some(b'-' | b'_'));
    let shaped = stands && rest.len() == 32 && rest.bytes().all(is_hex) && mixed(rest) && !is_filler(rest);
    (shaped && line(text, at).to_ascii_lowercase().contains("mailgun")).then(|| Found {
        at,
        secret: format!("{mark}{rest}"),
        prefix: mark,
        sure: false,
    })
}

pub(super) const ISSUER: Issuer = Issuer::warns("Mailgun", &[Form::around("Mailgun key", &["key-"], key)]);

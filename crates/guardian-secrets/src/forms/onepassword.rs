//! 1Password: tokens of service accounts, and the Secret Key of an account.

use super::*;

/// `A3`, then groups of capitals and digits of set lengths.
fn secret_key(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let rest = ahead(text, at + mark.len(), |b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-');
    let shaped = parts(rest, '-', &[6, 11, 5, 5, 5]) || parts(rest, '-', &[6, 6, 5, 5, 5, 5]);
    (begins(text, at) && shaped && mixed(rest) && !is_filler(rest)).then(|| Found {
        at,
        secret: format!("{mark}{rest}"),
        prefix: mark,
        sure: true,
    })
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "1Password",
    &[
        Form::token("1Password service token", &["ops_eyJ"], is_base64, |t| sure(long(t.rest, 200))),
        Form::around("1Password Secret Key", &["A3-"], secret_key),
    ],
);

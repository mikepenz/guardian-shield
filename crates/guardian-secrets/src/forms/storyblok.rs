//! Storyblok: personal access tokens. Those of today start with `sb_pat_`. The older ones have no start of their own and
//! no form that the company sets down, so they only warn.

use super::*;

fn token(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let head = behind(text, at, is_alphanumeric);
    let rest = ahead(text, at + mark.len(), is_url_safe);
    let start = at - head.len();
    let shaped = head.len() == 22 && parts(rest, '-', &[6, 20]) && rest.bytes().take(6).all(is_digit) && !is_filler(head);
    shaped.then(|| Found { at: start, secret: format!("{head}{mark}{rest}"), prefix: "", sure: false })
}

const KIND: &str = "Storyblok token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Storyblok",
    &[
        // 43 characters follow the start, `_` and `-` among them. The length is not set down, so a few less count too.
        Form::token(KIND, &["sb_pat_"], is_url_safe, |t| sure(long(t.rest, 40))),
        Form::around(KIND, &["tt-"], token),
    ],
);

//! Storyblok: personal access tokens. The company sets down no form, so it only warns.

use super::*;

fn token(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let head = behind(text, at, is_alphanumeric);
    let rest = ahead(text, at + mark.len(), is_url_safe);
    let start = at - head.len();
    let shaped = head.len() == 22 && parts(rest, '-', &[6, 20]) && rest.bytes().take(6).all(is_digit) && !is_filler(head);
    shaped.then(|| Found { at: start, secret: format!("{head}{mark}{rest}"), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns("Storyblok", &[Form::around("Storyblok token", &["tt-"], token)]);

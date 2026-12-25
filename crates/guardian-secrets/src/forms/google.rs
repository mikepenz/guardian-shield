//! Google. Many API keys are meant to be public, as in web pages and mobile apps, so they only warn. Keys for Gemini
//! and the secrets of OAuth clients are not.

use super::*;

const TOKEN: &str = "Google OAuth token";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Google",
    &[
        Form::token("Google API key", &["AIza"], is_url_safe, |t| warn(t.rest.len() == 35)),
        Form::token("Google auth key", &["AQ.Ab8"], is_url_safe, |t| sure(long(t.rest, 40))),
        Form::token("Google auth key", &["AQ."], is_url_safe, |t| warn(t.rest.len() >= 40 && random(t.rest))),
        Form::token("Google OAuth client secret", &["GOCSPX-"], is_url_safe, |t| sure(long(t.rest, 24))),
        // Refresh and access tokens, whose form Google does not set down.
        Form::token(TOKEN, &["1//"], is_url_safe, |t| warn(t.rest.len() >= 40 && random(t.rest))),
        Form::token(TOKEN, &["ya29."], |b| is_url_safe(b) || b == b'.', |t| warn(t.rest.len() >= 40 && random(t.rest))),
    ],
);

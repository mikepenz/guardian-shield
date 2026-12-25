//! Twilio: its secrets are 32 characters with no form of their own, so only the name before one gives it away.

use super::*;

fn secret(text: &str, at: usize, name: &'static str) -> Option<Found> {
    let (at, value) = after_name(text, at + name.len(), is_alphanumeric);
    (value.len() == 32 && mixed(value) && !is_filler(value)).then(|| Found { at, secret: value.to_owned(), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns(
    "Twilio",
    &[Form::around(
        "Twilio secret",
        &["TWILIO_AUTH_TOKEN", "TWILIO_API_SECRET", "TWILIO_API_KEY_SECRET", "twilio_auth_token", "twilioAuthToken"],
        secret,
    )],
);

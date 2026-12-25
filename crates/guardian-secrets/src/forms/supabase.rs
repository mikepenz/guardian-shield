//! Supabase: secret keys, tokens for managing, and the older keys that are signed data naming a role. Keys that are
//! meant to be public are left alone.

use super::*;

/// The older key that may do everything. Its twin for the role `anon` is public.
fn service_role(text: &str, at: usize, _: &'static str) -> Option<Found> {
    let token = jwt::read(text, at)?;
    let claim = |name: &str| token.claims[name].as_str();
    let ours = claim("iss") == Some("supabase") && claim("role") == Some("service_role");
    (ours && !token.expired()).then(|| Found { at, secret: token.whole.to_owned(), prefix: "", sure: true })
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Supabase",
    &[
        Form::token("Supabase secret key", &["sb_secret_"], is_url_safe, |t| sure(t.rest.len() >= 31 && random(t.rest))),
        Form::token("Supabase token", &["sbp_"], is_hex, |t| sure(t.rest.len() == 40 && mixed(t.rest))),
        Form::around("Supabase service key", &["eyJ"], service_role),
    ],
);

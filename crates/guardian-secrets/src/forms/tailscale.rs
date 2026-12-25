//! Tailscale: the kind, the id of the key, `-` and the key.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Tailscale",
    &[Form::token("Tailscale key", &["tskey-auth-", "tskey-api-", "tskey-client-", "tskey-scim-", "tskey-webhook-"], is_url_safe, |t| {
        sure(t.rest.rsplit_once('-').is_some_and(|(_, key)| long(key, 24)))
    })],
);

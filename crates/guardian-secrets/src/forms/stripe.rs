//! Stripe. Test keys move no money and are often shown in documentation, so they only warn.

use super::*;

pub(super) const ISSUER: Issuer = Issuer::stops(
    "Stripe",
    &[
        Form::token("Stripe key", &["sk_live_", "rk_live_", "sk_org_live_"], is_alphanumeric, |t| sure(t.rest.len() >= 24)),
        Form::token("Stripe test key", &["sk_test_", "rk_test_", "sk_org_test_"], is_alphanumeric, |t| warn(t.rest.len() >= 24)),
        // Its length is not set down, so a short one only warns.
        Form::token("Stripe webhook secret", &["whsec_"], is_base64, |t| long(t.rest, 24).then_some(t.rest.len() >= 32)),
    ],
);

//! Weights & Biases.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("Weights & Biases", &[Form::token("Weights & Biases key", &["wandb_v1_"], is_url_safe, |t| sure(long(t.rest, 70)))]);

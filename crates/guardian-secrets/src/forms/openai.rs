//! OpenAI.

use super::*;

const KIND: &str = "OpenAI key";

pub(super) const ISSUER: Issuer = Issuer::stops(
    "OpenAI",
    &[
        Form::token(KIND, &["sk-proj-", "sk-svcacct-", "sk-admin-"], is_url_safe, |t| sure(t.rest.len() >= 40)),
        // Older keys have only `sk-`, and the name of the company written in base64 inside.
        Form::token(KIND, &["sk-"], is_url_safe, |t| sure(t.rest.len() >= 40 && t.rest.contains("T3BlbkFJ"))),
    ],
);

use super::feature;
use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};
use std::collections::BTreeSet;

pub struct SecretAlerts;

impl Check for SecretAlerts {
    fn id(&self) -> &'static str {
        "code-secrets-open"
    }
    fn title(&self) -> &'static str {
        "Secrets that were found"
    }
    fn why(&self) -> &'static str {
        "A secret that reached GitHub has to be seen as known to others until it is revoked."
    }
    fn page(&self) -> &'static str {
        "security/secret-scanning"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if feature(repo, "secret_scanning") != Some(true) {
            return Ok(None);
        }
        // `hide_secret` leaves the secrets themselves out of the answer.
        let Some(open) = repo.read("secret-scanning/alerts?state=open&hide_secret=true&per_page=100")? else { return Ok(None) };
        let open = open.as_array().map_or(&[][..], Vec::as_slice);
        if open.is_empty() {
            return Ok(Some(Found::good("No secret that GitHub found is still open.")));
        }
        let kinds: BTreeSet<String> = open.iter().filter_map(|a| a["secret_type_display_name"].as_str()).map(shown).collect();
        let at_least = if open.len() == 100 { "At least " } else { "" };
        Ok(Some(
            Found::bad(
                format!(
                    "{at_least}{} found by GitHub {} still open.",
                    count(open.len(), "secret"),
                    if open.len() == 1 { "is" } else { "are" }
                ),
                "Revoke each one at the service it belongs to, then close its alert.",
            )
            .details(few(kinds.into_iter().collect())),
        ))
    }
}

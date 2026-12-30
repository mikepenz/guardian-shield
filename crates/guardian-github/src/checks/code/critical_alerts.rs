use super::alerting;
use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};
use std::collections::BTreeSet;

pub struct CriticalAlerts;

impl Check for CriticalAlerts {
    fn id(&self) -> &'static str {
        "code-critical"
    }
    fn title(&self) -> &'static str {
        "Critical problems in dependencies"
    }
    fn why(&self) -> &'static str {
        "These are known, so others can look for who still uses them."
    }
    fn page(&self) -> &'static str {
        "security/dependabot"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if !alerting(repo)? {
            return Ok(None);
        }
        let Some(open) = repo.read("dependabot/alerts?state=open&severity=critical&per_page=100")? else { return Ok(None) };
        let open = open.as_array().map_or(&[][..], Vec::as_slice);
        if open.is_empty() {
            return Ok(Some(Found::good("No critical alert is open.")));
        }
        let packages: BTreeSet<String> = open.iter().filter_map(|a| a["dependency"]["package"]["name"].as_str()).map(shown).collect();
        let at_least = if open.len() == 100 { "At least " } else { "" };
        Ok(Some(
            Found::weak(
                format!("{at_least}{} open.", count(open.len(), "critical alert")),
                "Update what they name, or dismiss what does not apply.",
            )
            .details(few(packages.into_iter().collect())),
        ))
    }
}

use super::alerting;
use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct DependabotAlerts;

impl Check for DependabotAlerts {
    fn id(&self) -> &'static str {
        "code-alerts"
    }
    fn title(&self) -> &'static str {
        "Alerts about dependencies"
    }
    fn why(&self) -> &'static str {
        "A problem that becomes known in something you use goes unnoticed without them."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        Ok(Some(if alerting(repo)? {
            Found::good("Dependabot tells you about known problems in dependencies.")
        } else {
            Found::weak("Dependabot alerts are off.", "Turn on Dependabot alerts.").command(gh("PUT", repo, "vulnerability-alerts", ""))
        }))
    }
}

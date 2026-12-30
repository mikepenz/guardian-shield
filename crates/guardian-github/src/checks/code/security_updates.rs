use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct SecurityUpdates;

impl Check for SecurityUpdates {
    fn id(&self) -> &'static str {
        "code-updates"
    }
    fn title(&self) -> &'static str {
        "Security updates of dependencies"
    }
    fn why(&self) -> &'static str {
        "Dependabot can open a pull request with the fix as soon as there is one."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let now = repo.read("automated-security-fixes")?;
        Ok(Some(if now.is_some_and(|n| n["enabled"] == true && n["paused"] != true) {
            Found::good("Dependabot opens pull requests for security fixes.")
        } else {
            Found::weak("Dependabot opens no pull requests for security fixes.", "Turn on Dependabot security updates.").command(gh(
                "PUT",
                repo,
                "automated-security-fixes",
                "",
            ))
        }))
    }
}

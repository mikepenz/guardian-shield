use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Reporting;

impl Check for Reporting {
    fn id(&self) -> &'static str {
        "code-reporting"
    }
    fn title(&self) -> &'static str {
        "Private vulnerability reports"
    }
    fn why(&self) -> &'static str {
        "Without it, who finds a hole has only public issues to tell you about it."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if repo.private {
            return Ok(None);
        }
        Ok(Some(if repo.need("private-vulnerability-reporting")?["enabled"] == true {
            Found::good("Vulnerabilities can be reported to you in private.")
        } else {
            Found::weak("Vulnerabilities cannot be reported in private.", "Turn on private vulnerability reporting.").command(gh(
                "PUT",
                repo,
                "private-vulnerability-reporting",
                "",
            ))
        }))
    }
}

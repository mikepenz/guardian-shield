use super::on;
use crate::{
    Problem,
    checks::{Check, Found, count},
    repo::Repo,
};

pub struct Runners;

impl Check for Runners {
    fn id(&self) -> &'static str {
        "actions-runners"
    }
    fn title(&self) -> &'static str {
        "Runners of your own"
    }
    fn why(&self) -> &'static str {
        "A runner of your own keeps what one job leaves behind. In a public repository, a stranger's pull request can get onto your machine."
    }
    fn page(&self) -> &'static str {
        "settings/actions/runners"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if on(repo)?.is_none() {
            return Ok(None);
        }
        let n = repo.need("actions/runners?per_page=1")?["total_count"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
        Ok(Some(match n {
            0 => Found::good("No self-hosted runner."),
            _ if repo.private => Found::good(format!("{}, in a private repository.", count(n, "self-hosted runner"))),
            _ => Found::bad(
                format!("This public repository has {}.", count(n, "self-hosted runner")),
                "Use GitHub's runners for public repositories, or remove yours.",
            ),
        }))
    }
}

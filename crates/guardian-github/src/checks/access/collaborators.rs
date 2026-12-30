use super::all;
use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};

pub struct Collaborators;

impl Check for Collaborators {
    fn id(&self) -> &'static str {
        "access-collaborators"
    }
    fn title(&self) -> &'static str {
        "Others who can write"
    }
    fn why(&self) -> &'static str {
        "Each of their accounts is one more way into your code."
    }
    fn page(&self) -> &'static str {
        "settings/access"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let others: Vec<String> = all(repo, "collaborators?affiliation=direct&per_page=100")?
            .iter()
            .filter(|c| c["permissions"]["push"] == true)
            .filter_map(|c| c["login"].as_str())
            .filter(|login| !login.eq_ignore_ascii_case(&repo.name.owner))
            .map(shown)
            .collect();
        Ok(Some(if others.is_empty() {
            Found::good("Nobody else was given the right to write.")
        } else {
            let text = format!("{} can write to the repository.", count(others.len(), "other account"));
            Found::weak(text, "Remove whoever no longer needs it.").details(few(others))
        }))
    }
}

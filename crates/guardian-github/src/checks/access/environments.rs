use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};

pub struct Environments;

impl Check for Environments {
    fn id(&self) -> &'static str {
        "access-environments"
    }
    fn title(&self) -> &'static str {
        "Deployment environments"
    }
    fn why(&self) -> &'static str {
        "An environment with no rule gives its secrets to a workflow on any branch."
    }
    fn page(&self) -> &'static str {
        "settings/environments"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let listed = repo.read("environments?per_page=100")?.unwrap_or_default();
        let all = listed["environments"].as_array().map_or(&[][..], Vec::as_slice);
        if all.is_empty() {
            return Ok(None);
        }
        let open: Vec<String> = all
            .iter()
            .filter(|e| e["protection_rules"].as_array().is_none_or(Vec::is_empty) && e["deployment_branch_policy"].is_null())
            .filter_map(|e| e["name"].as_str())
            .map(shown)
            .collect();
        Ok(Some(if open.is_empty() {
            Found::good("Every environment limits who can deploy to it.")
        } else {
            let text = format!("{} can be used from any branch.", count(open.len(), "environment"));
            Found::weak(text, "Limit each to the branches that deploy, or require a reviewer.").details(few(open))
        }))
    }
}

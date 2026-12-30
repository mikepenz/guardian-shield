use super::{branch, guards, on_default_branch};
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct Review;

impl Check for Review {
    fn id(&self) -> &'static str {
        "branch-review"
    }
    fn title(&self) -> &'static str {
        "Changes go through pull requests"
    }
    fn why(&self) -> &'static str {
        "A push straight to the default branch skips every check that runs on pull requests."
    }
    fn page(&self) -> &'static str {
        "settings/rules"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let Some(guards) = guards(repo)? else { return Ok(None) };
        let branch = branch(repo);
        if guards.review {
            return Ok(Some(Found::good(format!("{branch} takes changes through pull requests only."))));
        }
        let rule = r#"{"type":"pull_request","parameters":{"required_approving_review_count":0,"dismiss_stale_reviews_on_push":false,"require_code_owner_review":false,"require_last_push_approval":false,"required_review_thread_resolution":false}}"#;
        Ok(Some(
            Found::weak(format!("Anyone who can write can push straight to {branch}."), "Require a pull request before merging.")
                .command(on_default_branch(repo, "Require pull requests", rule)),
        ))
    }
}

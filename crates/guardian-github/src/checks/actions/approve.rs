use super::on;
use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Approve;

impl Check for Approve {
    fn id(&self) -> &'static str {
        "actions-approve"
    }
    fn title(&self) -> &'static str {
        "Workflows creating and approving pull requests"
    }
    fn why(&self) -> &'static str {
        "A workflow that may approve can satisfy a required review, so nobody has to look at the change."
    }
    fn page(&self) -> &'static str {
        "settings/actions"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if on(repo)?.is_none() {
            return Ok(None);
        }
        let rest = "actions/permissions/workflow";
        let now = repo.need(rest)?;
        if now["can_approve_pull_request_reviews"] != true {
            return Ok(Some(Found::good("Workflows cannot create or approve pull requests.")));
        }
        let token = if now["default_workflow_permissions"] == "write" { "write" } else { "read" };
        let found =
            Found::weak("Workflows can create and approve pull requests.", "Turn it off, unless a workflow of yours opens pull requests.");
        let command = gh("PUT", repo, rest, &format!("-f default_workflow_permissions={token} -F can_approve_pull_request_reviews=false"));
        Ok(Some(found.command(command)))
    }
}

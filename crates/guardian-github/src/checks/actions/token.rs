use super::on;
use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Token;

impl Check for Token {
    fn id(&self) -> &'static str {
        "actions-token"
    }
    fn title(&self) -> &'static str {
        "What a workflow's token may do"
    }
    fn why(&self) -> &'static str {
        "Every step of a workflow can use its token. One bad action with a writing token can change your code and releases."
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
        Ok(Some(match now["default_workflow_permissions"].as_str() {
            Some("read") => Found::good("The token can only read, unless a workflow asks for more."),
            Some("write") => Found::bad(
                "Every workflow gets a token that can write, unless it says otherwise.",
                "Choose “Read repository contents and packages permissions”. A job that writes then has to say so with `permissions:`.",
            )
            .command(gh(
                "PUT",
                repo,
                rest,
                &format!(
                    "-f default_workflow_permissions=read -F can_approve_pull_request_reviews={}",
                    now["can_approve_pull_request_reviews"] == true
                ),
            )),
            _ => Found::unknown("GitHub gave an answer about the token that is not known."),
        }))
    }
}

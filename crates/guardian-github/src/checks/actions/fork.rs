use super::on;
use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Fork;

impl Check for Fork {
    fn id(&self) -> &'static str {
        "actions-fork-approval"
    }
    fn title(&self) -> &'static str {
        "Workflows of pull requests from forks"
    }
    fn why(&self) -> &'static str {
        "A stranger's pull request can change what your workflows run. By default only the first one of an account is held back."
    }
    fn page(&self) -> &'static str {
        "settings/actions"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if on(repo)?.is_none() {
            return Ok(None);
        }
        Ok(Some(if repo.private { private(repo)? } else { public(repo)? }))
    }
}

fn public(repo: &Repo) -> Result<Found, Problem> {
    let rest = "actions/permissions/fork-pr-contributor-approval";
    let text = match repo.need(rest)?["approval_policy"].as_str() {
        Some("all_external_contributors") => return Ok(Found::good("Every outside contributor needs your approval before workflows run.")),
        Some("first_time_contributors") => "Only first-time contributors need approval. One harmless merged change is enough to skip it.",
        Some("first_time_contributors_new_to_github") => "Only accounts that are new to GitHub need approval.",
        _ => return Ok(Found::unknown("GitHub gave an answer about approvals that is not known.")),
    };
    Ok(Found::bad(text, "Choose “Require approval for all external contributors”.").command(gh(
        "PUT",
        repo,
        rest,
        "-f approval_policy=all_external_contributors",
    )))
}

fn private(repo: &Repo) -> Result<Found, Problem> {
    let rest = "actions/permissions/fork-pr-workflows-private-repos";
    let now = repo.need(rest)?;
    if now["run_workflows_from_fork_pull_requests"] != true {
        return Ok(Found::good("Pull requests from forks run no workflows."));
    }
    let text = if now["send_write_tokens_to_workflows"] == true {
        "Workflows of pull requests from forks get a token that can write."
    } else if now["send_secrets_and_variables"] == true {
        "Workflows of pull requests from forks get your secrets."
    } else if now["require_approval_for_fork_pr_workflows"] != true {
        "Workflows of pull requests from forks run without approval."
    } else {
        return Ok(Found::good("Workflows of forks need approval and get no secrets and no write token."));
    };
    Ok(Found::bad(text, "Require approval, and send forks no secrets and no write token.").command(gh(
        "PUT",
        repo,
        rest,
        "-F run_workflows_from_fork_pull_requests=true -F require_approval_for_fork_pr_workflows=true -F send_write_tokens_to_workflows=false -F send_secrets_and_variables=false",
    )))
}

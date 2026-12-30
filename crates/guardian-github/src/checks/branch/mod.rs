//! What protects the default branch, by rulesets or by the older branch protection.

pub mod history;
pub mod review;
pub mod signed;
pub mod status;

use crate::{
    Problem,
    checks::ruleset,
    repo::{Repo, encoded},
    shown,
};

#[derive(Default)]
struct Guards {
    no_deletion: bool,
    no_force: bool,
    review: bool,
    checks: bool,
    signed: bool,
}

/// `None` if there is no such branch, as in an empty repository.
fn guards(repo: &Repo) -> Result<Option<Guards>, Problem> {
    let branch = encoded(&repo.branch);
    let rules = repo.need(&format!("rules/branches/{branch}?per_page=100"))?;
    let classic = repo.ask(&format!("branches/{branch}/protection"))?;
    let classic = match classic.status {
        200 => Some(classic.body),
        404 if classic.body["message"] == "Branch not found" => return Ok(None),
        404 => None,
        _ => return Err(Problem::Refused(classic.message())),
    };
    let rule = |kind: &str| rules.as_array().is_some_and(|all| all.iter().any(|r| r["type"] == kind));
    let old = classic.as_ref();
    Ok(Some(Guards {
        no_deletion: rule("deletion") || old.is_some_and(|c| c["allow_deletions"]["enabled"] == false),
        no_force: rule("non_fast_forward") || old.is_some_and(|c| c["allow_force_pushes"]["enabled"] == false),
        review: rule("pull_request") || old.is_some_and(|c| c["required_pull_request_reviews"].is_object()),
        checks: rule("required_status_checks") || old.is_some_and(|c| c["required_status_checks"].is_object()),
        signed: rule("required_signatures") || old.is_some_and(|c| c["required_signatures"]["enabled"] == true),
    }))
}

fn on_default_branch(repo: &Repo, name: &str, rules: &str) -> String {
    ruleset(repo, name, "branch", "~DEFAULT_BRANCH", rules)
}

fn branch(repo: &Repo) -> String {
    shown(&repo.branch)
}

//! What GitHub looks for in the code and its dependencies, and how others can report what they find.

pub mod critical_alerts;
pub mod dependabot_alerts;
pub mod push_protection;
pub mod reporting;
pub mod scanning;
pub mod secret_alerts;
pub mod secret_scanning;
pub mod security_updates;

use crate::{
    Problem,
    checks::{Found, gh},
    repo::Repo,
};

/// `None` if GitHub tells nothing about it, as for a private repository on a plan without it.
fn feature(repo: &Repo, name: &str) -> Option<bool> {
    Some(repo.info["security_and_analysis"][name]["status"].as_str()? == "enabled")
}

/// A feature of secret scanning that should be on.
fn switch(repo: &Repo, name: &str, on: &str, off: &str) -> Found {
    match feature(repo, name) {
        Some(true) => Found::good(on),
        Some(false) => Found::bad(off, "Turn it on under Code security.").command(gh(
            "PATCH",
            repo,
            "",
            &format!("-f 'security_and_analysis[{name}][status]=enabled'"),
        )),
        None => Found::unknown("GitHub does not offer it for this repository."),
    }
}

/// Whether Dependabot alerts are on.
fn alerting(repo: &Repo) -> Result<bool, Problem> {
    let answer = repo.ask("vulnerability-alerts")?;
    match answer.status {
        204 => Ok(true),
        404 => Ok(false),
        _ => Err(Problem::Refused(answer.message())),
    }
}

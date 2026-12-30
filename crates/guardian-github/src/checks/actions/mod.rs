//! GitHub Actions: what may run, with which rights, and what the workflows do.

pub mod allowed;
pub mod approve;
pub mod files;
pub mod fork;
pub mod pinned;
pub mod runners;
pub mod token;

use crate::{Problem, repo::Repo};
use serde_json::Value;

fn settings(repo: &Repo) -> Result<Value, Problem> {
    repo.need("actions/permissions")
}

/// `None` if Actions are turned off, so nothing of them needs a check.
fn on(repo: &Repo) -> Result<Option<Value>, Problem> {
    let settings = settings(repo)?;
    Ok((settings["enabled"] == true).then_some(settings))
}

/// Which actions may run now, as it goes into a command.
fn allowed_now(settings: &Value) -> &'static str {
    match settings["allowed_actions"].as_str() {
        Some("selected") => "selected",
        Some("local_only") => "local_only",
        _ => "all",
    }
}

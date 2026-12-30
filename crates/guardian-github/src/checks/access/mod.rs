//! Who and what besides you gets in.

pub mod collaborators;
pub mod environments;
pub mod hooks;
pub mod keys;

use crate::{Problem, repo::Repo};
use serde_json::Value;

/// The first hundred, which is more than a repository usually has.
fn all(repo: &Repo, rest: &str) -> Result<Vec<Value>, Problem> {
    Ok(repo.need(rest)?.as_array().cloned().unwrap_or_default())
}

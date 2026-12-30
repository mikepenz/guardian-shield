//! What keeps a release as it was published.

pub mod immutable;
pub mod tags;

use crate::{Problem, repo::Repo};

/// The names of the newest tags.
fn tags_of(repo: &Repo) -> Result<Vec<String>, Problem> {
    let listed = repo.read("tags?per_page=100")?.unwrap_or_default();
    Ok(listed.as_array().into_iter().flatten().filter_map(|t| Some(t["name"].as_str()?.to_owned())).collect())
}

fn has_tags(repo: &Repo) -> Result<bool, Problem> {
    Ok(!tags_of(repo)?.is_empty())
}

/// A tag such as `v6` that its owner moves to every new release, as actions do.
fn moving(tag: &str) -> bool {
    tag.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn immutable(repo: &Repo) -> Result<bool, Problem> {
    Ok(repo.read("immutable-releases")?.is_some_and(|i| i["enabled"] == true || i["enforced_by_owner"] == true))
}

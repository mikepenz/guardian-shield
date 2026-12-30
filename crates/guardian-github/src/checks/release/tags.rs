use super::{immutable, moving, tags_of};
use crate::{
    Problem,
    checks::{Check, Found, ruleset},
    repo::Repo,
};

pub struct Tags;

impl Check for Tags {
    fn id(&self) -> &'static str {
        "release-tags"
    }
    fn title(&self) -> &'static str {
        "Release tags stay where they are"
    }
    fn why(&self) -> &'static str {
        "Who uses your release by its tag gets whatever the tag points to. A moved tag hands them other code."
    }
    fn page(&self) -> &'static str {
        "settings/rules"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let tags = tags_of(repo)?;
        if tags.is_empty() {
            return Ok(None);
        }
        // Where `v6` is moved on purpose, only the full versions can stay where they are.
        let majors = tags.iter().any(|t| moving(t));
        let (pattern, named) = if majors { ("refs/tags/v*.*", "like v1.2.3") } else { ("refs/tags/v*", "named v…") };
        let (mut deletion, mut update, mut force) = (false, false, false);
        let all = repo.need("rulesets?targets=tag&per_page=100")?;
        let active = all.as_array().into_iter().flatten().filter(|r| r["target"] == "tag" && r["enforcement"] == "active");
        for id in active.filter_map(|r| r["id"].as_u64()).take(10) {
            let rules = repo.need(&format!("rulesets/{id}"))?;
            let names = &rules["conditions"]["ref_name"];
            let covers = names["include"].as_array().is_some_and(|include| {
                include.iter().filter_map(|p| p.as_str()).any(|p| {
                    p == pattern
                        || (majors && p == "refs/tags/v*.*.*")
                        || ["~ALL", "refs/tags/v*", "refs/tags/*", "refs/tags/**", "refs/tags/**/*"].contains(&p)
                })
            }) && names["exclude"].as_array().is_none_or(Vec::is_empty);
            if covers {
                for rule in rules["rules"].as_array().into_iter().flatten() {
                    deletion |= rule["type"] == "deletion";
                    update |= rule["type"] == "update";
                    force |= rule["type"] == "non_fast_forward";
                }
            }
        }
        if deletion && update {
            return Ok(Some(Found::good(format!("Tags {named} can be neither moved nor deleted."))));
        }
        if deletion && force && immutable(repo)? {
            return Ok(Some(Found::good(format!("Tags {named} cannot be deleted or force-pushed, and published releases are locked."))));
        }
        let text = if deletion && force {
            format!("Tags {named} cannot be deleted, but nothing restricts updates, so one may still be moved to a later commit.")
        } else {
            format!("No ruleset keeps tags {named} from being moved or deleted.")
        };
        let fix = if majors {
            "Add a ruleset for tags `v*.*` that restricts updates and deletions. Tags such as `v1` stay free to move."
        } else {
            "Add a ruleset for tags `v*` that restricts updates and deletions."
        };
        let rules =
            r#"{"type":"deletion"},{"type":"non_fast_forward"},{"type":"update","parameters":{"update_allows_fetch_and_merge":false}}"#;
        Ok(Some(Found::weak(text, fix).command(ruleset(repo, "Release tags cannot be changed", "tag", pattern, rules))))
    }
}

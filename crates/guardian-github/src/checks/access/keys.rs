use super::all;
use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};

pub struct Keys;

impl Check for Keys {
    fn id(&self) -> &'static str {
        "access-keys"
    }
    fn title(&self) -> &'static str {
        "Deploy keys"
    }
    fn why(&self) -> &'static str {
        "A deploy key works without your account and its second factor, and does not run out."
    }
    fn page(&self) -> &'static str {
        "settings/keys"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let writers: Vec<String> = all(repo, "keys?per_page=100")?
            .iter()
            .filter(|k| k["read_only"] == false)
            .map(|k| shown(k["title"].as_str().unwrap_or("a key without a name")))
            .collect();
        Ok(Some(if writers.is_empty() {
            Found::good("No deploy key can write.")
        } else {
            let text = format!("{} can write to the repository.", count(writers.len(), "deploy key"));
            Found::weak(text, "Remove the keys you do not need, and add them again as read-only where that is enough.")
                .details(few(writers))
        }))
    }
}

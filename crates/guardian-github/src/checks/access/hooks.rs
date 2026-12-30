use super::all;
use crate::{
    Problem,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
};

pub struct Hooks;

impl Check for Hooks {
    fn id(&self) -> &'static str {
        "access-hooks"
    }
    fn title(&self) -> &'static str {
        "Webhooks"
    }
    fn why(&self) -> &'static str {
        "What a webhook sends can be read and changed on its way without verified encryption."
    }
    fn page(&self) -> &'static str {
        "settings/hooks"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let open: Vec<String> = all(repo, "hooks?per_page=100")?
            .iter()
            .filter(|h| h["active"] != false)
            .filter_map(|h| {
                let config = &h["config"];
                let url = config["url"].as_str().unwrap_or_default();
                let unchecked = config["insecure_ssl"] == "1" || config["insecure_ssl"] == 1;
                (unchecked || url.starts_with("http://")).then(|| host(url))
            })
            .collect();
        Ok(Some(if open.is_empty() {
            Found::good("No webhook sends without verified encryption.")
        } else {
            let text = format!("{} without verified encryption.", count(open.len(), "webhook"));
            Found::weak(text, "Use https and turn on SSL verification.").details(few(open))
        }))
    }
}

/// Only the host: the rest of the address often holds a token.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    shown(rest[..end].rsplit('@').next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_token_in_an_address_is_not_shown() {
        for url in ["http://ci.example/hook/s3cret", "http://user:s3cret@ci.example", "http://ci.example?token=s3cret", "ci.example"] {
            assert_eq!(super::host(url), "ci.example", "{url}");
        }
    }
}

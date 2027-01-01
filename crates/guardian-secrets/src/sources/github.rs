use super::{Hit, Place, Source};
use crate::{
    Finding, Kind, parse,
    plan::{Step, Vault, is_plain},
    values,
};

pub struct GitHub;

impl Source for GitHub {
    fn id(&self) -> &'static str {
        "github-cli"
    }
    fn title(&self) -> &'static str {
        "GitHub CLI"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".config/gh/hosts.yml")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut hits = Vec::new();
        // The names above the line, with how far each is indented.
        let mut above: Vec<(usize, &str)> = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            let indent = raw.len() - raw.trim_start().len();
            let Some((name, value)) = line.split_once(':').filter(|_| !line.starts_with('#')) else { continue };
            let value = parse::unquote(value.trim());
            above.retain(|&(i, _)| i < indent);
            if value.is_empty() {
                above.push((indent, name));
            } else if name == "oauth_token" && values::is_real(value) {
                let path: Vec<&str> = above.iter().map(|&(_, n)| n).chain([name]).collect();
                hits.push(Hit::new(n + 1, path.join("."), Kind::Token, value));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let host = finding.key.trim_end_matches(".oauth_token").split(".users.").next().unwrap_or_default();
        let host = if is_plain(host) && host.contains('.') { host } else { "github.com" };
        let own = host != "github.com" && !host.ends_with(".ghe.com");
        let name = if own { "GH_ENTERPRISE_TOKEN" } else { "GH_TOKEN" };
        let item = vault.item(&["github", host]);
        let host_line = if own { format!("\nGH_HOST={host}") } else { String::new() };
        let mut steps = vec![
            Step::say(format!(
                "On {host}, under Settings, Developer settings, make a new personal access token with only the rights you need."
            )),
            vault.store(&item, "the new token"),
        ];
        steps.extend(vault.env_file(&item, &format!("{name}={}{host_line}", vault.reference(&item)), "gh repo list"));
        steps.push(
            Step::copy(
                "Sign out, which removes the old token from the file and leaves it valid until the last step. A `gh` older than 2.106 does not know `--no-revoke` and never revokes, so leave it out there. Git over HTTPS may have used the token too, so check that pushing still works.",
                format!("gh auth logout --hostname {host} --no-revoke"),
            )
            .ending_access(),
        );
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "Then make sure the old token no longer works: on the website, under Settings, revoke GitHub CLI under Applications, or delete the token under Developer settings if you made it yourself.",
        )
    }
}

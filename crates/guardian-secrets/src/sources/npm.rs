use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind, parse,
    plan::{Step, Vault, is_plain, variable},
    values,
};

pub struct Npm;

fn is_npmrc(name: &str) -> bool {
    name == ".npmrc"
}

impl Source for Npm {
    fn id(&self) -> &'static str {
        "npm"
    }
    fn title(&self) -> &'static str {
        "npm"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".npmrc"), Place::InProjects(is_npmrc)]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut hits = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim(), parse::unquote(value.trim()));
            // Scoped to a registry, as in `//host/:_authToken`, or for all of them.
            let kind = match key.rsplit(':').next() {
                Some("_authToken") => Kind::Token,
                Some("_auth" | "_password") => Kind::Password,
                _ => continue,
            };
            if !line.starts_with(['#', ';']) && values::is_real(value) {
                hits.push(Hit::new(n + 1, key, kind, value));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let host = finding.key.strip_prefix("//").and_then(|k| k.split('/').next()).unwrap_or_default();
        let sort = match finding.key.rsplit(':').next() {
            Some("_auth") => "NPM_AUTH",
            Some("_password") => "NPM_PASSWORD",
            _ => "NPM_TOKEN",
        };
        let name = if host == "registry.npmjs.org" { sort.into() } else { variable(&[sort, host]) };
        // The key as it was in the file, unless it holds something odd.
        let setting = if is_plain(&finding.key) { finding.key.as_str() } else { "//registry.npmjs.org/:_authToken" };
        let mut steps = vault.keep_as_variables(finding.project(), &[&name], "npm publish");
        steps.insert(
            1,
            Step::copy(
                "In the .npmrc file, replace the line with this one. npm fills in the variable when it runs.",
                format!("{setting}=${{{name}}}"),
            ),
        );
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "On the website of the registry (for npmjs.com: your picture, then Access Tokens), make a new token or password, put it into the item and delete the old one.",
        )
    }
}

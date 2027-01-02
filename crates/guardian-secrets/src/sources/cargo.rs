use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind, parse,
    plan::{Step, Vault, is_plain, variable},
    values,
};

pub struct Cargo;

/// `None` for crates.io itself.
fn registry(key: &str) -> Option<&str> {
    key.strip_prefix("registries.")?.rsplit_once('.').map(|(name, _)| name)
}

impl Source for Cargo {
    fn id(&self) -> &'static str {
        "cargo"
    }
    fn title(&self) -> &'static str {
        "Cargo"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".cargo/credentials.toml"), Place::File(".cargo/credentials")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut hits = Vec::new();
        for entry in parse::ini(text) {
            let key: Vec<&str> = [entry.section, entry.key].into_iter().filter(|p| !p.is_empty()).collect();
            let key = key.join(".").replace(['"', '\''], "");
            let value = parse::unquote(entry.value);
            if matches!(key.rsplit('.').next(), Some("token" | "secret-key")) && values::is_real(value) {
                hits.push(Hit::new(entry.line, key, Kind::Token, value));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let registry = registry(&finding.key).filter(|r| is_plain(r));
        let logout = registry.map_or("cargo logout".into(), |r| format!("cargo logout --registry {r}"));
        let mut steps = if finding.key.ends_with("secret-key") {
            let item = vault.item(&["cargo", "secret-key"]);
            vec![
                vault.store(&item, "the secret key"),
                Step::say(
                    "Cargo's support for signing keys is still changing. Set up a credential provider as the Cargo book describes, so the key no longer has to be in the file.",
                ),
            ]
        } else {
            let name = registry.map_or("CARGO_REGISTRY_TOKEN".into(), |r| variable(&["CARGO_REGISTRIES", r, "TOKEN"]));
            vault.keep_as_variables(finding.project(), &[&name], "cargo publish")
        };
        steps.push(Step::copy("Remove the token from the file.", logout));
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "On the website of the registry (for crates.io: Account Settings, then API Tokens), make a new token, put it into the item and revoke the old one. `cargo logout` does not revoke it.",
        )
    }
}

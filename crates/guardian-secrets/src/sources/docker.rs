use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind,
    plan::{Step, Vault, is_plain},
    values,
};
use serde_json::Value;

pub struct Docker;

impl Source for Docker {
    fn id(&self) -> &'static str {
        "docker"
    }
    fn title(&self) -> &'static str {
        "Docker"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".docker/config.json")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        // The parser's own message is dropped: it can quote the file.
        let config: Value = serde_json::from_str(text).map_err(|_| "Not valid JSON.")?;
        let mut hits = Vec::new();
        for (registry, login) in config.get("auths").and_then(Value::as_object).into_iter().flatten() {
            for (field, kind) in [("auth", Kind::Password), ("identitytoken", Kind::Token), ("registrytoken", Kind::Token)] {
                let Some(secret) = login.get(field).and_then(Value::as_str).filter(|v| values::is_real(v)) else { continue };
                let from = text.find(&format!("\"{registry}\"")).unwrap_or(0);
                let at = text.get(from..).and_then(|t| t.find(&format!("\"{field}\""))).map_or(from, |i| from + i);
                let line = text.get(..at).map_or(1, |t| t.matches('\n').count() + 1);
                hits.push(Hit::new(line, format!("auths.{registry}.{field}"), kind, secret));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let registry = finding.key.strip_prefix("auths.").and_then(|k| k.rsplit_once('.')).map_or("", |(r, _)| r);
        // Docker Hub is the one that commands leave out.
        let (label, argument) = match registry {
            r if r.contains("index.docker.io") => ("docker-hub", String::new()),
            r if is_plain(r) => (r, format!(" {r}")),
            _ => ("registry", " REGISTRY".into()),
        };
        let item = vault.item(&["docker", label]);
        vec![
            vault.store(
                &item,
                "a new access token of the registry, or its password (the `auth` value in the file is the encoded login, not the password)",
            ),
            Step::copy(
                "In ~/.docker/config.json, set this at the top level, so Docker keeps logins in the keychain of macOS. Docker Desktop includes the helper it needs.",
                "\"credsStore\": \"osxkeychain\"",
            ),
            Step::copy("Log out, which removes the login from the file.", format!("docker logout{argument}")),
            match vault {
                Vault::OnePassword => Step::copy(
                    "Log in again with the secret from the vault. Put your own user name in.",
                    format!("op read \"{}\" | docker login{argument} --username YOUR_USERNAME --password-stdin", vault.reference(&item)),
                ),
                Vault::ProtonPass => Step::copy(
                    "Log in again. Put your own user name in, and paste the secret from Proton Pass when Docker asks for it. It isn’t shown.",
                    format!("docker login{argument} --username YOUR_USERNAME"),
                ),
            },
        ]
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "In your account at the registry, revoke the old access token or change the password. The new one belongs in the item, so log in again with it.",
        )
    }
}

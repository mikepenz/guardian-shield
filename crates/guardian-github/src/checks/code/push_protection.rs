use super::switch;
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct PushProtection;

impl Check for PushProtection {
    fn id(&self) -> &'static str {
        "code-push-protection"
    }
    fn title(&self) -> &'static str {
        "Push protection for secrets"
    }
    fn why(&self) -> &'static str {
        "It stops a push with a secret before the secret is on GitHub, where it would have to be revoked."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let (on, off) = ("Pushes that contain a known kind of secret are stopped.", "A push with a secret in it goes through.");
        Ok(Some(switch(repo, "secret_scanning_push_protection", on, off)))
    }
}

use super::switch;
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct SecretScanning;

impl Check for SecretScanning {
    fn id(&self) -> &'static str {
        "code-secret-scanning"
    }
    fn title(&self) -> &'static str {
        "Secret scanning"
    }
    fn why(&self) -> &'static str {
        "A token in the code is found and used within minutes. GitHub can tell you about it."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        Ok(Some(switch(repo, "secret_scanning", "GitHub looks for secrets in the code.", "GitHub does not look for secrets in the code.")))
    }
}

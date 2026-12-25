//! The places where secrets are known to lie, one file each.

mod aws;
mod cargo;
mod docker;
mod dotenv;
mod github;
mod gradle;
mod maven;
mod netrc;
mod npm;
mod pypi;
mod shell;
mod ssh;

use crate::{Finding, Kind, plan::{Step, Vault}, values};

pub use dotenv::is_env_file;

pub enum Place {
    /// A file, below the home folder.
    File(&'static str),
    /// Every file directly in a folder below the home folder.
    FilesIn(&'static str),
    /// Files anywhere in the project folders, picked by name.
    InProjects(fn(&str) -> bool),
}

/// A secret in a text.
pub struct Hit {
    /// Only for [`crate::known`]. It is never part of a [`Finding`].
    pub secret: String,
    pub line: usize,
    pub key: String,
    pub kind: Kind,
    pub hint: String,
}

impl Hit {
    pub fn new(line: usize, key: impl Into<String>, kind: Kind, secret: &str) -> Self {
        Self { secret: secret.to_owned(), line, key: safe_key(key.into(), secret), kind, hint: values::hint(secret) }
    }
}

/// Keys come from the file too, so one that holds a login or a token is not passed on.
fn safe_key(mut key: String, secret: &str) -> String {
    if let Some((start, after)) = key.split_once("//")
        && let Some((_, host)) = after.rsplit_once('@')
    {
        key = format!("{start}//{host}");
    }
    let token = key.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))).any(|part| values::prefix(part).is_some());
    if token || (secret.len() >= 4 && key.contains(secret)) { "(hidden)".into() } else { key }
}

pub trait Source: Sync {
    /// Stable key.
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn places(&self) -> &'static [Place];
    /// The secrets in one file. The error is fixed text, so it cannot repeat what the file says.
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str>;
    /// How to get the secret out of the file and still use it.
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step>;
    /// How to replace the secret.
    fn rotate(&self, finding: &Finding) -> Step;
}

pub const ALL: &[&dyn Source] = &[&npm::Npm, &pypi::Pypi, &cargo::Cargo, &gradle::Gradle, &maven::Maven, &netrc::Netrc, &aws::Aws, &docker::Docker, &github::GitHub, &shell::Shell, &ssh::Ssh, &dotenv::Dotenv];

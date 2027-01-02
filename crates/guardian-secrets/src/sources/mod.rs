//! The places where secrets are known to lie, one file each.

mod agents;
mod android;
mod aws;
mod cargo;
mod cloud;
mod composer;
mod database;
mod docker;
mod dotenv;
mod git;
mod github;
mod gradle;
mod gradle_scripts;
mod history;
mod javascript;
mod maven;
mod netrc;
mod npm;
mod pypi;
mod python;
mod shell;
mod ssh;
mod tool;

use crate::{
    Finding, Kind, files,
    plan::{Step, Vault},
    reach::Rank,
    values,
};
use std::path::{Path, PathBuf};

pub use dotenv::is_env_file;

pub enum Place {
    /// A file, below the home folder.
    File(&'static str),
    /// Every file directly in a folder below the home folder.
    FilesIn(&'static str),
    /// Files anywhere in the project folders, picked by name.
    InProjects(fn(&str) -> bool),
    /// A file below every repository in the project folders.
    InRepositories(&'static str),
}

/// A secret in a text, without the secret.
pub struct Hit {
    pub line: usize,
    pub key: String,
    pub kind: Kind,
    pub hint: String,
    /// How many lines after the first the secret takes up.
    pub more_lines: usize,
    /// Told by the form of the secret alone.
    pub by_form: bool,
    /// Only for finding copies of it, see [`crate::known`].
    pub secret: Option<String>,
}

impl Hit {
    pub fn new(line: usize, key: impl Into<String>, kind: Kind, secret: &str) -> Self {
        Self {
            line,
            key: safe_key(key.into(), secret),
            kind,
            hint: values::hint(secret),
            more_lines: secret.matches('\n').count(),
            by_form: false,
            secret: Some(secret.to_owned()),
        }
    }
    /// One that no name told. It goes by the name of its form, and `prefix` is the public start of such a token.
    pub fn formed(line: usize, form: &str, kind: Kind, prefix: &str) -> Self {
        Self { line, key: form.into(), kind, hint: format!("{prefix}…"), more_lines: 0, by_form: true, secret: None }
    }
}

/// The step that takes out a secret that only its form gave away.
pub(crate) fn take_out(finding: &Finding) -> Step {
    Step::say(format!("Take it out of line {} of {}.", finding.line, finding.file.display()))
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
    /// How urgent replacing it is once malware may have read it.
    fn rank(&self) -> Rank {
        Rank::Rest
    }
    /// Larger files are told as unread.
    fn limit(&self) -> u64 {
        files::MAX_SIZE
    }
    /// The files that one of this source loads, which are read the same way.
    fn includes(&self, _home: &Path, _text: &str) -> Vec<PathBuf> {
        Vec::new()
    }
    /// How to take out a secret that only its form gave away.
    fn removal(&self, finding: &Finding) -> Step {
        take_out(finding)
    }
}

/// A file is read by the first that names it, so those that follow what a file loads come last.
pub const ALL: &[&dyn Source] = &[
    &npm::Npm,
    &javascript::YARN,
    &javascript::BUN,
    &pypi::Pypi,
    &python::PIP,
    &python::UV,
    &cargo::Cargo,
    &gradle::Gradle,
    &gradle_scripts::GRADLE_SCRIPTS,
    &android::Android,
    &maven::Maven,
    &composer::COMPOSER,
    &netrc::Netrc,
    &git::GIT,
    &aws::Aws,
    &cloud::GCLOUD,
    &cloud::AZURE,
    &cloud::KUBERNETES,
    &cloud::TERRAFORM,
    &docker::Docker,
    &github::GitHub,
    &database::POSTGRES,
    &database::MYSQL,
    &agents::AGENTS,
    &history::HISTORY,
    &ssh::Ssh,
    &dotenv::Dotenv,
    &shell::Shell,
];

//! Steps for a person. Commands never hold a secret, and what a file says goes into one only if it is harmless there.

use crate::{Finding, sources::ALL};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    /// A command or a line to copy.
    pub copy: Option<String>,
}

impl Step {
    pub(crate) fn say(text: impl Into<String>) -> Self {
        Self { text: text.into(), copy: None }
    }
    pub(crate) fn copy(text: impl Into<String>, copy: impl Into<String>) -> Self {
        Self { text: text.into(), copy: Some(copy.into()) }
    }
}

#[derive(Serialize, Debug)]
pub struct Plan {
    pub onepassword: Vec<Step>,
    pub protonpass: Vec<Step>,
}

/// Safe to put into a command as it is.
pub(crate) fn is_plain(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('-') && text.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
}

/// A path as one word of a shell command.
pub(crate) fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// `["MAVEN", "my-repo"]` becomes `MAVEN_MY_REPO`.
pub(crate) fn variable(parts: &[&str]) -> String {
    let parts: Vec<String> = parts
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect())
        .collect();
    parts.join("_")
}

#[derive(Clone, Copy)]
pub(crate) enum Vault {
    OnePassword,
    ProtonPass,
}

impl Vault {
    /// A name for an item: lowercase words with dashes.
    pub fn item(self, parts: &[&str]) -> String {
        let all = parts.join("-").to_ascii_lowercase();
        let words: Vec<&str> = all.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
        words.join("-")
    }
    pub fn reference(self, item: &str) -> String {
        match self {
            Self::OnePassword => format!("op://Private/{item}/password"),
            Self::ProtonPass => format!("pass://Personal/{item}/password"),
        }
    }
    pub fn store(self, item: &str, what: &str) -> Step {
        let (app, sort, vault) = match self {
            Self::OnePassword => ("1Password", "Password", "Private"),
            Self::ProtonPass => ("Proton Pass", "login", "Personal"),
        };
        Step::say(format!(
            "In the {app} app, make a {sort} item named {item} in your {vault} vault, and put {what} into its password field. If your vault has another name, use that name in the references below."
        ))
    }
    /// Runs a command with the references of an env file filled in.
    pub fn run(self, env_file: &str, command: &str) -> String {
        match self {
            Self::OnePassword => format!("op run --env-file=\"{env_file}\" -- {command}"),
            Self::ProtonPass => format!("pass-cli run --env-file \"{env_file}\" -- {command}"),
        }
    }
    /// A file of references outside any project, and how to use it.
    pub fn env_file(self, name: &str, lines: &str, command: &str) -> [Step; 2] {
        [
            Step::copy(
                format!("Make the file ~/.config/secret-refs/{name}.env with these contents. It holds only references, never a secret."),
                lines,
            ),
            Step::copy(
                "Run what needs the secret through the password manager. The command is an example.",
                self.run(&format!("$HOME/.config/secret-refs/{name}.env"), command),
            ),
        ]
    }
    /// One item for each variable: store it, refer to it and run with it.
    pub fn keep_as_variables(self, names: &[&str], command: &str) -> Vec<Step> {
        let items: Vec<String> = names.iter().map(|n| self.item(&[n])).collect();
        let mut steps: Vec<Step> = items.iter().map(|i| self.store(i, "the secret from the file")).collect();
        let lines: Vec<String> = names.iter().zip(&items).map(|(n, i)| format!("{n}={}", self.reference(i))).collect();
        steps.extend(self.env_file(&items.join("-"), &lines.join("\n"), command));
        steps
    }
}

/// How to move the secret of a finding into 1Password or Proton Pass. Ends with replacing it.
pub fn plan(finding: &Finding) -> Plan {
    let steps = |vault: Vault| {
        let tool = match vault {
            Vault::OnePassword => "the 1Password app and its command line tool `op`",
            Vault::ProtonPass => "Proton Pass and its command line tool `pass-cli`",
        };
        let mut steps = vec![Step::say(format!(
            "Do these steps yourself, and never paste the secret into a chat with an agent. You need {tool}, signed in."
        ))];
        if finding.others_can_read {
            steps.push(Step::copy(
                "Other accounts on this Mac can read the file. Close it to them.",
                format!("chmod 600 {}", quote(&finding.file)),
            ));
        }
        for source in ALL.iter().filter(|s| s.id() == finding.source) {
            steps.extend(source.steps(finding, vault));
            let rotate = source.rotate(finding);
            steps.push(Step {
                text: format!("Replace the secret, because it has been lying around in plain text. {}", rotate.text),
                ..rotate
            });
        }
        steps
    };
    Plan { onepassword: steps(Vault::OnePassword), protonpass: steps(Vault::ProtonPass) }
}

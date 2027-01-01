//! Steps for a person. Commands never hold a secret, and what a file says goes into one only if it is harmless there.

use crate::{Finding, formed, sources::ALL};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    /// A command or a line to copy.
    pub copy: Option<String>,
    /// Revokes a secret or signs out. Not to be done while malware may be on this Mac: see [`Step::ending_access`].
    pub ends_access: bool,
}

impl Step {
    pub(crate) fn say(text: impl Into<String>) -> Self {
        Self { text: text.into(), copy: None, ends_access: false }
    }
    pub(crate) fn copy(text: impl Into<String>, copy: impl Into<String>) -> Self {
        Self { text: text.into(), copy: Some(copy.into()), ends_access: false }
    }
    /// For a step that takes a token out of use or signs out. Some malware destroys files when that happens to a token
    /// it stole, so the app holds such a step back while malware is known.
    pub(crate) fn ending_access(mut self) -> Self {
        self.ends_access = true;
        self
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
    /// One item for each variable: store it, refer to it and run with it. `project` is the folder of a project's file
    /// and empty otherwise, so that two projects do not share an item.
    pub fn keep_as_variables(self, project: &str, names: &[&str], command: &str) -> Vec<Step> {
        let items: Vec<String> = names.iter().map(|n| self.item(&[project, n])).collect();
        let mut steps: Vec<Step> = items.iter().map(|i| self.store(i, "the secret from the file")).collect();
        let lines: Vec<String> = names.iter().zip(&items).map(|(n, i)| format!("{n}={}", self.reference(i))).collect();
        steps.extend(self.env_file(&items.join("-"), &lines.join("\n"), command));
        steps
    }
}

/// For a file of a project, how to see whether Git has it too.
fn committed(finding: &Finding) -> Option<Step> {
    let (folder, name) = (finding.file.parent()?, finding.file.file_name()?);
    // What is inside `.git` is never committed.
    let inside = finding.file.components().any(|c| c.as_os_str() == ".git");
    (finding.in_project && !inside).then(|| {
        Step::copy(
            "Check whether the file was ever committed. If it was, the secret is in the history too, and in every copy of it.",
            format!("git -C {} log --all --oneline -- {}", quote(folder), quote(Path::new(name))),
        )
    })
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
            if finding.by_form {
                steps.extend(formed::steps(finding, vault));
                steps.push(source.removal(finding));
            } else {
                steps.extend(source.steps(finding, vault));
            }
            steps.extend(committed(finding));
            let rotate = if finding.by_form { formed::rotate() } else { source.rotate(finding) };
            let text = format!(
                "Replace the secret, because it has been lying around in plain text. If this Mac may have run malware, remove that before you revoke anything. {}",
                rotate.text
            );
            steps.push(Step { text, ..rotate }.ending_access());
        }
        steps
    };
    Plan { onepassword: steps(Vault::OnePassword), protonpass: steps(Vault::ProtonPass) }
}

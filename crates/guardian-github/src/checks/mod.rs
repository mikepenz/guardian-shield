//! One file for each check, in the folder of its area. The area is the start of its key.

mod access;
mod actions;
mod branch;
mod code;
mod push;
mod release;

use crate::{Finding, Outcome, Problem, State, repo::Repo};

pub(crate) trait Check: Sync {
    /// Stable key, which starts with the area.
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn why(&self) -> &'static str;
    /// Where a person changes it, below the address of the repository.
    fn page(&self) -> &'static str;
    /// GitHub tells nothing about it, so a person has to look.
    fn manual(&self) -> bool {
        false
    }
    /// `None` if there is nothing to check in this repository.
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem>;
}

/// What a check found. See [`Finding`] for what each part is.
pub(crate) struct Found {
    state: State,
    text: String,
    fix: String,
    command: String,
    details: Vec<String>,
}

impl Found {
    fn new(state: State, text: impl Into<String>, fix: impl Into<String>) -> Self {
        Self { state, text: text.into(), fix: fix.into(), command: String::new(), details: Vec::new() }
    }
    fn good(text: impl Into<String>) -> Self {
        Self::new(State::Good, text, "")
    }
    fn weak(text: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(State::Weak, text, fix)
    }
    fn bad(text: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(State::Bad, text, fix)
    }
    fn unknown(text: impl Into<String>) -> Self {
        Self::new(State::Unknown, text, "")
    }
    fn command(mut self, command: impl Into<String>) -> Self {
        self.command = command.into();
        self
    }
    fn details(mut self, details: Vec<String>) -> Self {
        self.details = details;
        self
    }
}

/// In the order that they are shown where they are equally bad.
pub(crate) const ALL: &[&dyn Check] = &[
    &actions::allowed::Allowed,
    &actions::pinned::Pinned,
    &actions::fork::Fork,
    &actions::token::Token,
    &actions::approve::Approve,
    &actions::runners::Runners,
    &actions::files::Files,
    &branch::history::History,
    &branch::review::Review,
    &branch::status::Status,
    &branch::signed::Signed,
    &release::tags::Tags,
    &release::immutable::Immutable,
    &code::secret_scanning::SecretScanning,
    &code::push_protection::PushProtection,
    &code::secret_alerts::SecretAlerts,
    &code::dependabot_alerts::DependabotAlerts,
    &code::security_updates::SecurityUpdates,
    &code::critical_alerts::CriticalAlerts,
    &code::scanning::Scanning,
    &code::reporting::Reporting,
    &access::keys::Keys,
    &access::hooks::Hooks,
    &access::collaborators::Collaborators,
    &access::environments::Environments,
    &push::limit::Limit,
];

/// Only a problem that makes every other question useless is one here.
pub(crate) fn find(repo: &Repo, check: &dyn Check) -> Result<Option<Finding>, Problem> {
    let found = match check.run(repo) {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(None),
        Err(e) if e.ends_all() => return Err(e),
        Err(e) => Found::unknown(format!("This could not be checked: {e}.")),
    };
    let id = check.id();
    Ok(Some(Finding {
        id,
        area: id.split_once('-').map_or(id, |(area, _)| area),
        title: check.title(),
        why: check.why(),
        link: format!("https://github.com/{}/{}", repo.name, check.page()),
        manual: check.manual(),
        details: found.details,
        command: found.command,
        outcome: Outcome { state: found.state, text: found.text, fix: found.fix.into() },
    }))
}

/// A command that turns something on. `rest` comes after the address of the repository.
fn gh(method: &str, repo: &Repo, rest: &str, fields: &str) -> String {
    let rest = if rest.is_empty() { String::new() } else { format!("/{rest}") };
    let fields = if fields.is_empty() { String::new() } else { format!(" {fields}") };
    format!("gh api --method {method} repos/{}{rest}{fields}", repo.name)
}

/// A command that adds a ruleset. It adds to what is there and takes nothing away.
fn ruleset(repo: &Repo, name: &str, target: &str, include: &str, rules: &str) -> String {
    format!(
        "{} --input - <<'EOF'\n{{\"name\":\"{name}\",\"target\":\"{target}\",\"enforcement\":\"active\",\"conditions\":{{\"ref_name\":{{\"include\":[\"{include}\"],\"exclude\":[]}}}},\"rules\":[{rules}]}}\nEOF",
        gh("POST", repo, "rulesets", "")
    )
}

/// `1 secret`, `2 secrets`.
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// A list of a limited length.
fn few(mut all: Vec<String>) -> Vec<String> {
    const MOST: usize = 30;
    if all.len() > MOST {
        let more = all.len() - MOST;
        all.truncate(MOST);
        all.push(format!("and {more} more"));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_has_words_and_a_key_of_its_own() {
        for (i, c) in ALL.iter().enumerate() {
            assert!(["actions-", "branch-", "release-", "code-", "access-", "push-"].iter().any(|a| c.id().starts_with(a)), "{}", c.id());
            assert!(!c.title().is_empty() && c.why().ends_with('.'), "{}", c.id());
            assert!(ALL[..i].iter().all(|o| o.id() != c.id()), "{}", c.id());
        }
    }
}

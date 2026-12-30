//! One repository while it is looked at. Checks share what was asked already, so nothing is asked twice.

use crate::{
    Problem,
    gh::{Answer, Gh},
    workflows::{self, Scan, Workflows},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, OnceLock},
};

/// A name that can safely be part of an address and of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    pub owner: String,
    pub repo: String,
}

impl Name {
    pub fn read(full: &str) -> Option<Self> {
        let part = |p: &str| {
            !p.is_empty() && p.len() <= 100 && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        let (owner, repo) = full.split_once('/')?;
        (part(owner) && part(repo) && !owner.starts_with('-')).then(|| Self { owner: owner.into(), repo: repo.into() })
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.repo)
    }
}

/// For one part of an address, such as the name of a branch.
pub(crate) fn encoded(part: &str) -> String {
    part.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

type Asked = Arc<OnceLock<Result<Answer, Problem>>>;

pub(crate) struct Repo<'a> {
    gh: &'a Gh,
    pub scanner: Option<&'a Scan>,
    pub name: Name,
    pub private: bool,
    /// The default branch.
    pub branch: String,
    /// What GitHub tells about the repository itself.
    pub info: Value,
    asked: Mutex<HashMap<String, Asked>>,
    workflows: OnceLock<Result<Workflows, Problem>>,
}

impl<'a> Repo<'a> {
    pub fn new(gh: &'a Gh, scanner: Option<&'a Scan>, name: Name, info: Value) -> Self {
        Self {
            gh,
            scanner,
            name,
            private: info["private"] == true,
            branch: info["default_branch"].as_str().unwrap_or("main").to_owned(),
            info,
            asked: Mutex::default(),
            workflows: OnceLock::new(),
        }
    }

    /// `rest` comes after the address of the repository. Empty for its root.
    pub fn ask(&self, rest: &str) -> Result<Answer, Problem> {
        let once = self.asked.lock().unwrap_or_else(|e| e.into_inner()).entry(rest.to_owned()).or_default().clone();
        once.get_or_init(|| self.gh.get(&format!("repos/{}/{rest}", self.name))).clone()
    }

    /// `None` if there is no such thing. Any other no is a [`Problem::Refused`].
    pub fn read(&self, rest: &str) -> Result<Option<Value>, Problem> {
        let answer = self.ask(rest)?;
        match answer.status {
            200..300 => Ok(Some(answer.body)),
            404 => Ok(None),
            _ => Err(Problem::Refused(answer.message())),
        }
    }

    /// For what has to be there.
    pub fn need(&self, rest: &str) -> Result<Value, Problem> {
        let answer = self.ask(rest)?;
        match answer.status {
            200..300 => Ok(answer.body),
            _ => Err(Problem::Refused(answer.message())),
        }
    }

    pub fn workflows(&self) -> Result<&Workflows, Problem> {
        self.workflows.get_or_init(|| workflows::fetch(self)).as_ref().map_err(Clone::clone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_repositories_go_into_an_address() {
        assert_eq!(Name::read("me/a.b-c_d").map(|n| n.to_string()), Some("me/a.b-c_d".into()));
        for bad in ["me", "me/", "/a", "me/a/b", "me/..", "../a", "me/a?x=1", "me/a b", "-me/a", "me/a#", "me/%2e%2e", "me/ä"] {
            assert_eq!(Name::read(bad), None, "{bad}");
        }
        assert_eq!(encoded("release/1.0?#%"), "release%2F1.0%3F%23%25");
    }
}

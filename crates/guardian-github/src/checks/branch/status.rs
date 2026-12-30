use super::{branch, guards};
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct Status;

impl Check for Status {
    fn id(&self) -> &'static str {
        "branch-checks"
    }
    fn title(&self) -> &'static str {
        "Checks have to pass"
    }
    fn why(&self) -> &'static str {
        "Without required checks, a change can be merged while its tests or security checks fail."
    }
    fn page(&self) -> &'static str {
        "settings/rules"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let Some(guards) = guards(repo)? else { return Ok(None) };
        let branch = branch(repo);
        if guards.checks {
            return Ok(Some(Found::good(format!("{branch} takes changes only after required checks pass."))));
        }
        // Without workflows there is usually nothing to require.
        if repo.workflows().is_ok_and(|w| w.runnable().next().is_none() && w.unread == 0) {
            return Ok(None);
        }
        Ok(Some(Found::weak(
            format!("Changes can reach {branch} while checks fail."),
            "Require the status checks of your workflows before merging.",
        )))
    }
}

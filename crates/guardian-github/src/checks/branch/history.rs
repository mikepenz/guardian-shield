use super::{branch, guards, on_default_branch};
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct History;

impl Check for History {
    fn id(&self) -> &'static str {
        "branch-history"
    }
    fn title(&self) -> &'static str {
        "History of the default branch"
    }
    fn why(&self) -> &'static str {
        "With a force push or by deleting the branch, a stolen token can replace your code without a trace in its history."
    }
    fn page(&self) -> &'static str {
        "settings/rules"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let Some(guards) = guards(repo)? else { return Ok(None) };
        let branch = branch(repo);
        let can = match (guards.no_force, guards.no_deletion) {
            (true, true) => return Ok(Some(Found::good(format!("{branch} can be neither force-pushed nor deleted.")))),
            (false, false) => "force-pushed and deleted",
            (false, true) => "force-pushed",
            (true, false) => "deleted",
        };
        let command = on_default_branch(repo, "Keep the history", r#"{"type":"deletion"},{"type":"non_fast_forward"}"#);
        Ok(Some(
            Found::bad(format!("{branch} can be {can}."), "Add a ruleset for the default branch that blocks force pushes and deletion.")
                .command(command),
        ))
    }
}

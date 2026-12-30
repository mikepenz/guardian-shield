use super::{branch, guards, on_default_branch};
use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

pub struct Signed;

impl Check for Signed {
    fn id(&self) -> &'static str {
        "branch-signed"
    }
    fn title(&self) -> &'static str {
        "Signed commits"
    }
    fn why(&self) -> &'static str {
        "Anyone can write any name on a commit. A signature shows that it really comes from its author."
    }
    fn page(&self) -> &'static str {
        "settings/rules"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let Some(guards) = guards(repo)? else { return Ok(None) };
        let branch = branch(repo);
        if guards.signed {
            return Ok(Some(Found::good(format!("{branch} takes signed commits only."))));
        }
        Ok(Some(
            Found::weak(
                format!("{branch} takes commits without a signature."),
                "Set up commit signing, then require signed commits. Unsigned commits are refused from then on.",
            )
            .command(on_default_branch(repo, "Signed commits", r#"{"type":"required_signatures"}"#)),
        ))
    }
}

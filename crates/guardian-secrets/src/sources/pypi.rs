use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind, parse,
    plan::{Step, Vault},
    values,
};

pub struct Pypi;

impl Source for Pypi {
    fn id(&self) -> &'static str {
        "pypi"
    }
    fn title(&self) -> &'static str {
        "PyPI"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".pypirc")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let secrets = parse::ini(text).into_iter().filter(|e| e.key.eq_ignore_ascii_case("password") && values::is_real(e.value));
        Ok(secrets
            .map(|e| {
                Hit::new(
                    e.line,
                    format!("{}.password", e.section),
                    if values::prefix(e.value).is_some() { Kind::Token } else { Kind::Password },
                    e.value,
                )
            })
            .collect())
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let item = vault.item(&["pypi", finding.key.trim_end_matches(".password")]);
        let reference = vault.reference(&item);
        let user = if finding.kind == Kind::Token { "__token__" } else { "YOUR_USERNAME" };
        let mut steps = vec![vault.store(&item, "the value after `password`")];
        steps.extend(vault.env_file(&item, &format!("TWINE_USERNAME={user}\nTWINE_PASSWORD={reference}"), "twine upload dist/*"));
        if finding.kind == Kind::Token {
            steps.push(Step::copy(
                "If you publish with uv, put this line in the same file instead.",
                format!("UV_PUBLISH_TOKEN={reference}"),
            ));
        }
        steps.push(Step::say("Delete the `password` line from ~/.pypirc."));
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "On the website of the index (for pypi.org: Account settings, then API tokens), make a new token or password, put it into the item and remove the old one.",
        )
    }
}

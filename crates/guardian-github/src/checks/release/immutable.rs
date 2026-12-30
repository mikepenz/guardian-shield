use super::{has_tags, immutable};
use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Immutable;

impl Check for Immutable {
    fn id(&self) -> &'static str {
        "release-immutable"
    }
    fn title(&self) -> &'static str {
        "Immutable releases"
    }
    fn why(&self) -> &'static str {
        "Without it, the files of a published release can be swapped for others under the same name."
    }
    fn page(&self) -> &'static str {
        "settings"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if !has_tags(repo)? {
            return Ok(None);
        }
        if immutable(repo)? {
            return Ok(Some(Found::good("Published releases and their files cannot be changed.")));
        }
        Ok(Some(
            Found::weak("Published releases can be changed afterwards.", "Turn on “Release immutability”. It counts for new releases.")
                .command(gh("PUT", repo, "immutable-releases", "")),
        ))
    }
}

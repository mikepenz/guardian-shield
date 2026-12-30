use crate::{
    Problem,
    checks::{Check, Found},
    repo::Repo,
};

/// GitHub has no way to read this setting.
pub struct Limit;

impl Check for Limit {
    fn id(&self) -> &'static str {
        "push-limit"
    }
    fn title(&self) -> &'static str {
        "Branches and tags in one push"
    }
    fn why(&self) -> &'static str {
        "A limit stops a push that would overwrite or delete many branches and tags at once."
    }
    fn page(&self) -> &'static str {
        "settings"
    }
    fn manual(&self) -> bool {
        true
    }
    fn run(&self, _: &Repo) -> Result<Option<Found>, Problem> {
        let mut found = Found::unknown("GitHub gives no way to read this setting.");
        found.fix = "Under “Pushes”, limit how many branches and tags one push can update to 5.".into();
        Ok(Some(found))
    }
}

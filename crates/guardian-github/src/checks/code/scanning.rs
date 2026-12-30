use crate::{
    Problem,
    checks::{Check, Found, gh},
    repo::Repo,
};

pub struct Scanning;

impl Check for Scanning {
    fn id(&self) -> &'static str {
        "code-scanning"
    }
    fn title(&self) -> &'static str {
        "Code scanning"
    }
    fn why(&self) -> &'static str {
        "It reads every change for mistakes that attackers use, such as injected commands."
    }
    fn page(&self) -> &'static str {
        "settings/security_analysis"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let done = repo.ask("code-scanning/analyses?per_page=1")?;
        match done.status {
            200 if done.body.as_array().is_some_and(|all| !all.is_empty()) => return Ok(Some(Found::good("The code is scanned."))),
            // A private repository without it cannot tell whether it could have it.
            403 if repo.private => return Ok(Some(Found::unknown("Code scanning is not turned on or not offered for this repository."))),
            200 | 403 | 404 => {}
            _ => return Err(Problem::Refused(done.message())),
        }
        let setup = repo.read("code-scanning/default-setup");
        if matches!(&setup, Ok(Some(s)) if s["state"] == "configured") {
            return Ok(Some(Found::good("Code scanning is set up.")));
        }
        Ok(Some(
            Found::weak("Nothing scans the code.", "Turn on CodeQL default setup, if it knows the languages of this repository.")
                .command(gh("PATCH", repo, "code-scanning/default-setup", "-f state=configured")),
        ))
    }
}

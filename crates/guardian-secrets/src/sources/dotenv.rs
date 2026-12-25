use super::{Hit, Place, Source};
use crate::{
    Finding, parse,
    plan::{Step, Vault},
    values,
};

pub struct Dotenv;

/// `.env` and `.env.something`, but not the files that show what to fill in.
pub fn is_env_file(name: &str) -> bool {
    name.strip_prefix(".env").is_some_and(|rest| {
        (rest.is_empty() || rest.starts_with('.')) && !rest.split('.').any(|part| matches!(part, "example" | "sample" | "template"))
    })
}

impl Source for Dotenv {
    fn id(&self) -> &'static str {
        "dotenv"
    }
    fn title(&self) -> &'static str {
        ".env file"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::InProjects(is_env_file)]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let set = parse::assignments(text, false).into_iter().filter(|a| !a.is_expanded());
        Ok(set.filter_map(|a| values::judge(a.name, &a.value).map(|(kind, secret)| Hit::new(a.line, a.name, kind, secret))).collect())
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let project = finding.file.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or_default();
        let item = vault.item(&[project, &finding.key]);
        let name = if values::is_variable_name(&finding.key) { finding.key.as_str() } else { "NAME" };
        let file = finding.file.file_name().and_then(|n| n.to_str()).filter(|n| crate::plan::is_plain(n)).unwrap_or(".env");
        vec![
            vault.store(&item, "the whole value"),
            Step::copy("In the file, replace the value with a reference to the item.", format!("{name}=\"{}\"", vault.reference(&item))),
            Step::copy("In the project folder, start what needs the file through the password manager.", vault.run(file, "YOUR_COMMAND")),
            Step::copy(
                "Check whether the file was ever committed. If it was, the secret is in the history too, and in every copy of it.",
                format!("git log --all --oneline -- {file}"),
            ),
        ]
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say("Where the secret was issued (the service, the database), make a new one, put it into the item and revoke the old one.")
    }
}

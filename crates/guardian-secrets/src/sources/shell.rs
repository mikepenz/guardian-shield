use super::{Hit, Place, Source};
use crate::{
    Finding, parse,
    plan::{Step, Vault, variable},
    values,
};

pub struct Shell;

impl Source for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }
    fn title(&self) -> &'static str {
        "Shell profile"
    }
    fn places(&self) -> &'static [Place] {
        &[
            Place::File(".zshrc"),
            Place::File(".zshenv"),
            Place::File(".zprofile"),
            Place::File(".bashrc"),
            Place::File(".bash_profile"),
            Place::File(".profile"),
        ]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let exported = parse::assignments(text, true).into_iter().filter(|a| a.exported && !a.is_expanded());
        Ok(exported.filter_map(|a| values::judge(a.name, &a.value).map(|(kind, secret)| Hit::new(a.line, a.name, kind, secret))).collect())
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let name = if values::is_variable_name(&finding.key) { finding.key.clone() } else { variable(&[&finding.key]) };
        let mut steps = vault.keep_as_variables(&[&name], "YOUR_COMMAND");
        steps.push(Step::say(
            "Delete the `export` line from the profile and open a new terminal. Only the commands started as above get the secret.",
        ));
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say("Where the secret was issued, make a new one, put it into the item and revoke the old one.")
    }
}

use super::{Hit, Place, Source};
use crate::{
    Finding,
    plan::{Step, Vault},
    values,
};

pub struct Gradle;

/// Lines of a properties file, those ending in a backslash joined with the next.
fn lines(text: &str) -> Vec<(usize, String)> {
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim_start();
        if !open && line.starts_with(['#', '!']) {
            continue;
        }
        let continues = line.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1;
        let part = if continues { line.strip_suffix('\\').unwrap_or(line) } else { line };
        match lines.last_mut().filter(|_| open) {
            Some((_, whole)) => whole.push_str(part),
            None => lines.push((n + 1, part.into())),
        }
        open = continues;
    }
    lines
}

impl Source for Gradle {
    fn id(&self) -> &'static str {
        "gradle"
    }
    fn title(&self) -> &'static str {
        "Gradle"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".gradle/gradle.properties")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut hits = Vec::new();
        for (line, text) in lines(text) {
            let Some((name, rest)) = text.split_once(|c: char| matches!(c, '=' | ':') || c.is_whitespace()) else { continue };
            let value = rest.trim_start();
            let value = value.strip_prefix(['=', ':']).unwrap_or(value).trim();
            if let Some((kind, secret)) = values::judge(name, value) {
                hits.push(Hit::new(line, name, kind, secret));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        if values::is_variable_name(&finding.key) {
            let mut steps = vault.keep_as_variables(&[&format!("ORG_GRADLE_PROJECT_{}", finding.key)], "./gradlew publish");
            steps.push(Step::say("Delete the line from ~/.gradle/gradle.properties. Gradle takes the property from the variable instead."));
            return steps;
        }
        let item = vault.item(&["gradle", &finding.key]);
        let name = crate::plan::variable(&["GRADLE", &finding.key]);
        let mut steps = vec![vault.store(&item, "the value of the property")];
        steps.push(Step::say(format!("The property name cannot be a variable name. In the build scripts that use it, read it from the variable {name} instead, with `providers.environmentVariable(\"{name}\")`.")));
        steps.extend(vault.env_file(&item, &format!("{name}={}", vault.reference(&item)), "./gradlew publish"));
        steps.push(Step::say("Delete the line from ~/.gradle/gradle.properties."));
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "Where the secret was issued (repository, signing or service account), make a new one, put it into the item and revoke the old one.",
        )
    }
}

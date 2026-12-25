use super::there;
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use std::io;

pub struct GradleVerification;

const NAME: &str = "org.gradle.dependency.verification";

impl Check for GradleVerification {
    fn id(&self) -> &'static str {
        "tools-gradle-verification"
    }
    fn title(&self) -> &'static str {
        "Dependency verification of Gradle"
    }
    fn why(&self) -> &'static str {
        "In projects that record checksums, verification stops a dependency whose file was swapped."
    }
    fn applies(&self, mac: &Mac) -> bool {
        there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let text = mac.read_home(".gradle/gradle.properties")?.unwrap_or_default();
        let lines = text.lines().map(str::trim_start).filter(|l| !l.starts_with(['#', '!']));
        let value = lines.filter_map(|l| l.strip_prefix(NAME)?.strip_prefix([' ', '\t', '=', ':'])).next_back();
        let fix = "Remove the line org.gradle.dependency.verification from ~/.gradle/gradle.properties.";
        match value.map(|v| v.trim_matches([' ', '\t', '=', ':']).to_ascii_lowercase()).as_deref() {
            Some("off") => Outcome::bad("Gradle verifies no dependency (org.gradle.dependency.verification).", fix),
            Some("lenient") => Outcome::weak("Gradle only warns about a dependency that fails verification.", fix),
            _ => Outcome::good("Nothing of yours turns off the verification that a project asks for."),
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        vec![Edit { file: ".gradle/gradle.properties", form: Form::Properties, name: NAME, value: None }]
    }
}

//! The properties files of a project that build scripts read themselves, most of them for Android.

use super::{Hit, Place, Source, gradle};
use crate::reach::Rank;
use crate::{
    Finding,
    plan::{Step, Vault, variable},
};

pub struct Android;

fn is_read_by_scripts(name: &str) -> bool {
    matches!(name, "local.properties" | "keystore.properties" | "secrets.properties" | "signing.properties")
}

impl Source for Android {
    fn id(&self) -> &'static str {
        "android"
    }
    fn title(&self) -> &'static str {
        "Project properties"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::InProjects(is_read_by_scripts)]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        // The password that every debug keystore of Android has is no secret.
        Ok(gradle::properties(text, |secret| secret != "android"))
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let name = variable(&[&finding.key]);
        let mut steps = vault.keep_as_variables(finding.project(), &[&name], "./gradlew assembleRelease");
        steps.push(Step::copy(
            "In the build script that reads this file, read the variable instead.",
            format!("providers.environmentVariable(\"{name}\")"),
        ));
        steps.push(Step::say(format!("Delete the line from {}.", finding.file.display())));
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "Where the secret was issued, make a new one, put it into the item and revoke the old one. A password of a signing key is changed with `keytool`.",
        )
    }
}

//! Gradle: an init script of ours, which every build reads from the user's folder, moves the repositories of Maven Central,
//! Google and the plugin portal to the server. It does so for the build, for its plugins and for the settings, whose
//! plugins are resolved before any project exists. Repositories that a person named otherwise are not touched.

use super::{BASE, Rule, start};
use crate::block::Block;

const SCRIPT: Block = Block {
    start: "// Guardian Shield server: start (added so Gradle downloads through the check on this Mac)",
    end: "// Guardian Shield server: end",
};
const TEMPLATE: &str = include_str!("gradle.init.groovy");

/// Another name of Google's repository, which sends tools on to it, and the path that it stands for.
const MAVEN_GOOGLE: (&str, &str) = ("maven.google.com", "/dl/android/maven2");

/// The hosts that the server has, and below which start of its path each is.
fn places() -> String {
    let own = ["repo.maven.apache.org", "repo1.maven.org", "dl.google.com", "plugins.gradle.org"]
        .into_iter()
        .filter_map(|host| Some(format!("'{host}': '{}'", start(host)?)));
    let other = start("dl.google.com").map(|start| format!("'{}': '{start}{}'", MAVEN_GOOGLE.0, MAVEN_GOOGLE.1));
    own.chain(other).collect::<Vec<_>>().join(", ")
}

pub(super) fn rules() -> Vec<Rule> {
    vec![Rule {
        name: "Gradle server",
        block: &SCRIPT,
        signs: &[".gradle"],
        file: ".gradle/init.d/guardian-shield.gradle",
        lines: |_, address| {
            let places = places();
            TEMPLATE.replace("@SERVER@", address).replace("@PLACES@", &places).lines().map(str::to_owned).collect()
        },
        ..BASE
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_script_names_every_host_of_the_server() {
        let lines = (rules()[0].lines)(Path::new("/f"), "https://127.0.0.1:31999");
        let script = lines.join("\n");
        assert!(script.contains("def guardianServer = 'https://127.0.0.1:31999'"), "{script}");
        for place in [
            "'repo.maven.apache.org': '_maven'",
            "'repo1.maven.org': '_repo1'",
            "'dl.google.com': '_google'",
            "'plugins.gradle.org': '_gradle-plugins'",
            "'maven.google.com': '_google/dl/android/maven2'",
        ] {
            assert!(script.contains(place), "{place}: {script}");
        }
        assert!(!script.contains('@'), "{script}");
        // Groovy has no use for our marks being inside its string quotes.
        assert!(lines.iter().all(|l| !l.contains(SCRIPT.start)));
    }

    #[test]
    fn google_has_one_more_name_that_the_registry_knows() {
        let maven = guardian_registry::by_id("maven").unwrap();
        assert!(maven.forwarders().contains(&MAVEN_GOOGLE.0));
        assert!(
            guardian_registry::classify(maven, "dl.google.com", &format!("{}/androidx/core/core/maven-metadata.xml", MAVEN_GOOGLE.1))
                .eq(&guardian_registry::Request::Listing { package: "androidx.core:core".into(), checksum: None })
        );
    }
}

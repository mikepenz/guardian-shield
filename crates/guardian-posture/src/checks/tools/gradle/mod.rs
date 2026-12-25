//! What the person has set up for every build of Gradle, in `~/.gradle`.

pub mod connection;
pub mod verification;

use crate::Mac;

fn there(mac: &Mac) -> bool {
    mac.has(".gradle") || mac.program("gradle").is_some()
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_scripts_that_allow_repositories_without_encryption() {
        let id = "tools-gradle-connection";
        for (file, text, wanted) in [
            ("init.gradle", "", Good),
            ("init.gradle", "maven { url = 'http://a.test'; allowInsecureProtocol = true }", Bad),
            ("init.d/a.gradle", "maven {\n  url 'http://a.test'\n  allowInsecureProtocol true\n}", Bad),
            ("init.d/a.init.gradle.kts", "maven { url = uri(repo); isAllowInsecureProtocol = true }", Bad),
            ("init.gradle.kts", "repository.setAllowInsecureProtocol(true)", Bad),
            ("init.gradle", "// allowInsecureProtocol = true\n/* allowInsecureProtocol = true */", Good),
            ("init.gradle", "maven { url 'http://localhost:8081'; allowInsecureProtocol = true }", Good),
            ("init.gradle", "allowInsecureProtocol = false", Good),
            ("init.d/a.gradle.off", "allowInsecureProtocol = true", Good),
        ] {
            let path = format!("me/.gradle/{file}");
            assert_eq!(Person::with(&[(&path, text)]).check(id).unwrap().0, wanted, "{text}");
        }
    }

    #[test]
    fn finds_verification_that_is_turned_off() {
        for (text, wanted) in [
            ("", Good),
            ("org.gradle.dependency.verification=strict", Good),
            ("org.gradle.dependency.verification = off", Bad),
            ("org.gradle.dependency.verification:lenient", Weak),
            ("# org.gradle.dependency.verification=off", Good),
            ("org.gradle.dependency.verification.console=verbose", Good),
        ] {
            assert_eq!(
                Person::with(&[("me/.gradle/gradle.properties", text)]).check("tools-gradle-verification").unwrap().0,
                wanted,
                "{text}"
            );
        }
    }
}

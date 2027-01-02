//! What the person has set up for every build of Gradle, in `~/.gradle`.

pub mod connection;
pub mod verification;

use super::proxy::Proxy;
use crate::Mac;
use std::io;

const PROPERTIES: &str = ".gradle/gradle.properties";

fn there(mac: &Mac) -> bool {
    mac.has(".gradle") || mac.program("gradle").is_some()
}

/// The last value of a line of a properties file with this name.
fn property<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let lines = text.lines().map(str::trim_start).filter(|l| !l.starts_with(['#', '!']));
    let value = lines.filter_map(|l| l.strip_prefix(name)?.strip_prefix([' ', '\t', '=', ':'])).next_back()?;
    Some(value.trim_matches([' ', '\t', '=', ':']))
}

/// The proxies of Java that builds would take for HTTPS.
pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    if !there(mac) {
        return Ok(Vec::new());
    }
    let text = mac.read_home(PROPERTIES)?.unwrap_or_default();
    let address = |host: &str, port: &str| {
        let host = property(&text, host)?;
        Some(property(&text, port).map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")))
    };
    let all = [("systemProp.https.proxyHost", "systemProp.https.proxyPort"), ("systemProp.socksProxyHost", "systemProp.socksProxyPort")];
    Ok(all.into_iter().filter_map(|(host, port)| Proxy::new("Gradle", &address(host, port)?)).collect())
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

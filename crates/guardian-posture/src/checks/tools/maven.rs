//! The mirrors of Maven, from its own settings and those of the person. Maven itself blocks other repositories without
//! encryption since version 3.8.1, but a mirror is taken as it is.

use crate::{Check, Mac, Outcome};
use guardian_format::{elements, unencrypted, xml};
use std::io;

const FILE: &str = ".m2/settings.xml";

pub struct MavenMirrors;

/// Id and address of every mirror that is in use. One without an address to use is there to block.
fn mirrors(text: &str) -> Vec<(String, Option<String>)> {
    let text = xml(text);
    let mirror = |m| {
        let first = |name| elements(m, name).next().unwrap_or_default();
        (first("id").to_owned(), (first("blocked") != "true").then(|| first("url").to_owned()))
    };
    elements(&text, "mirror").map(mirror).collect()
}

/// The settings that came with Maven.
fn global(mac: &Mac) -> io::Result<Option<String>> {
    let Some(program) = mac.program("mvn") else { return Ok(None) };
    let Some(folder) = program.parent().and_then(|bin| bin.parent()) else { return Ok(None) };
    // Homebrew keeps the whole of Maven one level deeper.
    for file in ["conf/settings.xml", "libexec/conf/settings.xml"] {
        if let Some(text) = crate::read(&folder.join(file))? {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

impl Check for MavenMirrors {
    fn id(&self) -> &'static str {
        "tools-maven-mirrors"
    }
    fn title(&self) -> &'static str {
        "Mirrors of Maven"
    }
    fn why(&self) -> &'static str {
        "Without encryption, someone on the network can swap what a build downloads and runs."
    }
    fn applies(&self, mac: &Mac) -> bool {
        mac.has(".m2") || mac.program("mvn").is_some()
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let mut all = mirrors(&mac.read_home(FILE)?.unwrap_or_default());
        // A mirror of the person replaces the one with the same id.
        let own: Vec<_> = all.iter().map(|(id, _)| id.clone()).collect();
        all.extend(mirrors(&global(mac)?.unwrap_or_default()).into_iter().filter(|(id, _)| !own.contains(id)));
        match all.iter().filter_map(|(_, url)| url.as_deref()).find_map(unencrypted) {
            Some(server) => Outcome::bad(
                format!("Maven gets packages without encryption from {server}."),
                "In ~/.m2/settings.xml or conf/settings.xml of Maven, change the address in <url> of the mirror from http:// to https://.",
            ),
            None => Outcome::good("No mirror lets Maven download without encryption."),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    fn mirror(id: &str, url: &str, more: &str) -> String {
        format!("<settings><mirrors>\n<mirror>\n  <id>{id}</id>\n  <url> {url} </url>{more}\n</mirror>\n</mirrors></settings>")
    }

    #[test]
    fn finds_mirrors_without_encryption() {
        let id = "tools-maven-mirrors";
        let check = |text: &str| Person::with(&[("me/.m2/settings.xml", text)]).check(id).unwrap().0;
        assert_eq!(check(""), Good);
        assert_eq!(check(&mirror("a", "https://a.test", "")), Good);
        assert_eq!(check(&mirror("a", "http://a.test/maven", "")), Bad);
        assert_eq!(check(&mirror("a", "http://0.0.0.0/", "<blocked>true</blocked>")), Good);
        assert_eq!(check(&format!("<!-- {} -->", mirror("a", "http://a.test", ""))), Good);
        assert_eq!(check("<repository><url>http://a.test</url></repository>"), Good, "blocked by Maven itself");
    }

    #[test]
    fn reads_the_settings_that_came_with_maven() {
        let with = |own: &str| {
            let global = mirror("a", "http://a.test", "");
            Person::with(&[
                ("bin/mvn", "->../maven/bin/mvn"),
                ("maven/bin/mvn", ""),
                ("maven/libexec/conf/settings.xml", &global),
                ("me/.m2/settings.xml", own),
            ])
            .check("tools-maven-mirrors")
            .unwrap()
            .0
        };
        assert_eq!(with(""), Bad);
        assert_eq!(with(&mirror("a", "https://a.test", "")), Good, "the person wins");
    }
}

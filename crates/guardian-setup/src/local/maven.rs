//! Maven: a global settings file of ours with mirrors, named with `-gs` from `~/.mavenrc`, which the start script of Maven
//! reads. The settings file of the person is not touched, and their own mirrors are listed first, so they win. A mirror
//! stands in for a repository by its id, so a repository that has another id is not moved and stays closed.

use super::{BASE, Rule, start};
use crate::block::Block;

const SETTINGS: Block = Block {
    start: "<!-- Guardian Shield server: start (added so Maven downloads through the check on this Mac) -->",
    end: "<!-- Guardian Shield server: end -->",
};
const MAVENRC: Block = Block {
    start: "# Guardian Shield server: start (added so Maven downloads through the check on this Mac)",
    end: "# Guardian Shield server: end",
};
/// In the folder of Maven. Not `settings.xml`, which is the person's.
const FILE: &str = ".m2/guardian-shield-settings.xml";

/// A mirror for each repository: its id, the ids that repositories commonly have, a host of the server, and where the
/// repository starts on that host.
const MIRRORS: [(&str, &str, &str, &str); 3] = [
    ("guardian-shield-central", "central,maven-central", "repo.maven.apache.org", "maven2/"),
    ("guardian-shield-google", "google,google-maven,google-maven-repo,maven-google", "dl.google.com", "dl/android/maven2/"),
    (
        "guardian-shield-gradle-plugins",
        "gradle-plugins,gradle-plugin-portal,gradlePluginPortal,plugins.gradle.org",
        "plugins.gradle.org",
        "m2/",
    ),
];

fn settings(address: &str) -> Vec<String> {
    let mut lines = vec!["<settings>".to_owned(), "  <mirrors>".to_owned()];
    for (id, of, host, path) in MIRRORS {
        let Some(start) = start(host) else { continue };
        lines.extend([
            "    <mirror>".to_owned(),
            format!("      <id>{id}</id>"),
            format!("      <mirrorOf>{of}</mirrorOf>"),
            format!("      <url>{address}/{start}/{path}</url>"),
            "    </mirror>".to_owned(),
        ]);
    }
    lines.extend(["  </mirrors>".to_owned(), "</settings>".to_owned()]);
    lines
}

/// Appended to what the person wrote, so that their own `-gs` counts first. Without one of ours twice, as the wrapper
/// script of a project and the script of Maven both read this file. Maven before 3.9 has no variable for options.
fn arguments() -> Vec<String> {
    let file = format!("\"$HOME/{FILE}\"");
    vec![format!(
        "case \" $* \" in *\" -gs \"*|*\" --global-settings \"*) ;; *) if [ -f {file} ]; then set -- \"$@\" -gs {file}; fi ;; esac"
    )]
}

pub(super) fn rules() -> Vec<Rule> {
    vec![
        Rule {
            name: "Maven server settings",
            block: &SETTINGS,
            signs: &[".m2", ".mavenrc"],
            file: FILE,
            conflicts: &["<settings"],
            lines: |_, address| settings(address),
            ..BASE
        },
        Rule {
            name: "Maven server",
            block: &MAVENRC,
            signs: &[".m2", ".mavenrc"],
            file: ".mavenrc",
            conflicts: &["-gs ", "--global-settings"],
            lines: |_, _| arguments(),
            ..BASE
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path, process::Command};

    #[test]
    fn every_mirror_names_a_repository_that_the_registry_knows() {
        let maven = guardian_registry::by_id("maven").unwrap();
        for (_, ids, host, path) in MIRRORS {
            assert!(!ids.is_empty() && !ids.contains(['*', '!', ' ']), "{ids}");
            assert!(path.ends_with('/') && !path.starts_with('/'));
            let request = guardian_registry::classify(maven, host, &format!("/{path}org/x/lib/maven-metadata.xml"));
            assert!(matches!(request, guardian_registry::Request::Listing { .. }), "{host}: {request:?}");
            assert!(maven.mounts().iter().any(|(_, h)| *h == host), "{host}");
        }
    }

    #[test]
    fn the_settings_have_a_mirror_for_each_repository() {
        let file = settings("http://127.0.0.1:31999").join("\n");
        assert_eq!(file.matches("<mirror>").count(), 3, "{file}");
        for url in [
            "<url>http://127.0.0.1:31999/_maven/maven2/</url>",
            "<url>http://127.0.0.1:31999/_google/dl/android/maven2/</url>",
            "<url>http://127.0.0.1:31999/_gradle-plugins/m2/</url>",
        ] {
            assert!(file.contains(url), "{url}: {file}");
        }
        assert!(file.contains("<mirrorOf>central,maven-central</mirrorOf>"));
        // Marks around the settings must keep it a document: comments may stand before and after the root element.
        let whole = SETTINGS.add("", &settings("https://127.0.0.1:1"), false);
        assert!(whole.starts_with("<!--") && whole.trim_end().ends_with("-->"), "{whole}");
    }

    /// What `mvn` does with this file: its script reads it, with the arguments of the person as its own.
    fn arguments_after(home: &Path, args: &[&str], shell: &str) -> String {
        let script = "for rc in 1 2; do . \"$HOME/.mavenrc\"; done; printf '%s|' \"$@\"";
        let out = Command::new(shell).args(["-c", script, "mvn"]).args(args).env("HOME", home).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn the_arguments_come_after_those_of_the_person_and_only_once() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join(".mavenrc"), format!("{}\n", arguments().join("\n"))).unwrap();
        let (yes, no) = (home.path().join(FILE), home.path().display().to_string());
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh"] {
            assert_eq!(arguments_after(home.path(), &["clean"], shell), "clean|", "no file of ours, nothing to name");
            fs::create_dir_all(yes.parent().unwrap()).unwrap();
            fs::write(&yes, "<settings/>").unwrap();
            assert_eq!(arguments_after(home.path(), &["clean", "install"], shell), format!("clean|install|-gs|{no}/{FILE}|"), "{shell}");
            assert_eq!(arguments_after(home.path(), &[], shell), format!("-gs|{no}/{FILE}|"), "{shell}");
            assert_eq!(arguments_after(home.path(), &["-gs", "/mine", "package"], shell), "-gs|/mine|package|", "{shell}");
            assert_eq!(arguments_after(home.path(), &["--global-settings", "/mine"], shell), "--global-settings|/mine|", "{shell}");
            fs::remove_file(&yes).unwrap();
        }
    }
}

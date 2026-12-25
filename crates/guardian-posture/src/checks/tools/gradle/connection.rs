use super::there;
use crate::{Check, Mac, Outcome};
use guardian_format::{script, unencrypted};
use std::{fs, io};

pub struct GradleConnection;

/// The scripts that run before every build.
fn scripts(mac: &Mac) -> io::Result<Vec<String>> {
    let mut files: Vec<_> = [".gradle/init.gradle", ".gradle/init.gradle.kts"].iter().filter_map(|f| mac.home(f)).collect();
    if let Some(folder) = mac.home(".gradle/init.d") {
        match fs::read_dir(mac.path(&folder)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            entries => {
                for entry in entries? {
                    let name = entry?.file_name().to_string_lossy().into_owned();
                    if name.ends_with(".gradle") || name.ends_with(".gradle.kts") {
                        files.push(folder.join(name));
                    }
                }
            }
        }
    }
    let texts = files.into_iter().map(|f| mac.read(f)).collect::<io::Result<Vec<_>>>()?;
    Ok(texts.into_iter().flatten().collect())
}

/// Whether the script sets `allowInsecureProtocol`, in any of the ways to write it.
fn allows(code: &str) -> bool {
    code.match_indices("llowInsecureProtocol")
        .any(|(i, word)| code[i + word.len()..].trim_start_matches([' ', '\t', '=', '(']).starts_with("true"))
}

impl Check for GradleConnection {
    fn id(&self) -> &'static str {
        "tools-gradle-connection"
    }
    fn title(&self) -> &'static str {
        "Connection of Gradle"
    }
    fn why(&self) -> &'static str {
        "Without encryption, someone on the network can swap what a build downloads and runs."
    }
    fn applies(&self, mac: &Mac) -> bool {
        there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let fix = "Use https:// for the repository, and remove allowInsecureProtocol from the init scripts in ~/.gradle.";
        for code in scripts(mac)?.iter().map(|s| script(s)).filter(|c| allows(c)) {
            let lower = code.to_ascii_lowercase();
            let addresses =
                lower.match_indices("http://").map(|(i, _)| code[i..].split(['"', '\'', ' ', '\n', ')']).next().unwrap_or_default());
            let mut addresses = addresses.peekable();
            // Without any address in the script, there is no telling where it leads.
            if addresses.peek().is_none() {
                return Outcome::bad("A Gradle init script allows repositories without encryption (allowInsecureProtocol).", fix);
            }
            if let Some(server) = addresses.find_map(unencrypted) {
                return Outcome::bad(format!("A Gradle init script gets packages without encryption from {server}."), fix);
            }
        }
        Outcome::good("No script of yours lets Gradle download without encryption.")
    }
}

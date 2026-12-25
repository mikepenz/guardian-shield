use super::{Hit, Place, Source};
use crate::{
    Finding, Kind,
    plan::{Step, Vault},
    values,
};

pub struct Netrc;

impl Source for Netrc {
    fn id(&self) -> &'static str {
        "netrc"
    }
    fn title(&self) -> &'static str {
        "netrc"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".netrc")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with('#'));
        let mut words = Vec::new();
        while let Some((n, line)) = lines.next() {
            // A macro runs up to the next empty line and may say anything.
            if line.split_whitespace().next() == Some("macdef") {
                lines.find(|(_, l)| l.trim().is_empty());
            } else {
                words.extend(line.split_whitespace().map(|w| (n + 1, w)));
            }
        }
        let mut hits = Vec::new();
        let mut words = words.into_iter();
        let mut machine = "default";
        while let Some((_, word)) = words.next() {
            match word {
                "machine" => machine = words.next().map_or("default", |(_, w)| w),
                "default" => machine = "default",
                // Taken, so that a login called "password" is not mistaken for the keyword.
                "login" | "account" => _ = words.next(),
                "password" => {
                    if let Some((line, value)) = words.next().filter(|(_, v)| values::is_real(v)) {
                        hits.push(Hit::new(line, format!("{machine}.password"), Kind::Password, value));
                    }
                }
                _ => {}
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let item = vault.item(&["netrc", finding.key.trim_end_matches(".password")]);
        vec![
            vault.store(&item, "the word after `password`, and the login next to it"),
            Step::say(
                "A netrc file cannot read from a password manager or a variable. Find out which tool uses this entry, and give it the secret in its own way: most read a token from a variable or have a sign-in command.",
            ),
            Step::copy(
                "For Git over HTTPS, let Git keep the login in the keychain of macOS.",
                "git config --global credential.helper osxkeychain",
            ),
            Step::say("Delete the entry from ~/.netrc, then try the tool again."),
        ]
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say("On the server of this entry, change the password or make a new token, put it into the item and revoke the old one.")
    }
}

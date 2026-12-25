use crate::{Check, Mac, Outcome, State};
use std::io;

pub struct SudoTouch;

/// The lines of a file that count, split into words.
fn rules(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().map(|l| l.split('#').next().unwrap_or_default().split_whitespace().collect()).filter(|w: &Vec<_>| !w.is_empty())
}

impl Check for SudoTouch {
    fn id(&self) -> &'static str {
        "sudo-touch-id"
    }
    fn title(&self) -> &'static str {
        "Touch ID for administrator rights"
    }
    fn why(&self) -> &'static str {
        "A password can be read or passed on. A fingerprint needs you at the Mac."
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let main = mac.read("/etc/pam.d/sudo")?.ok_or_else(|| io::Error::other("the settings of sudo were not found"))?;
        let touch = |text: &str| {
            rules(text).any(|w| w[0] == "auth" && w.iter().any(|w| w.rsplit('/').next().is_some_and(|w| w.starts_with("pam_tid.so"))))
        };
        let local = rules(&main).any(|w| w[0] == "auth" && w.contains(&"include") && w.contains(&"sudo_local"));
        let on = touch(&main) || (local && mac.read("/etc/pam.d/sudo_local")?.is_some_and(|t| touch(&t)));
        Ok(if on {
            Outcome { state: State::Good, text: "sudo asks for your fingerprint.".into(), fix: "".into() }
        } else {
            Outcome {
                state: State::Weak,
                text: "sudo asks for the password only.".into(),
                fix: "Add the line “auth sufficient pam_tid.so” to /etc/pam.d/sudo_local.".into(),
            }
        })
    }
}

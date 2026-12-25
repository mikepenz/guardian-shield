use super::sudoers::Sudoers;
use crate::{Check, Mac, Outcome, State};
use std::io;

pub struct SudoPassword;

impl Check for SudoPassword {
    fn id(&self) -> &'static str {
        "sudo-password"
    }
    fn title(&self) -> &'static str {
        "Password for administrator rights"
    }
    fn why(&self) -> &'static str {
        "With administrator rights, an agent or a bad package can turn off every protection of this Mac."
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let sudo = Sudoers::read(mac)?;
        let nobody = sudo.values("authenticate").any(|v| v == "off");
        let fix = "Remove the rules with NOPASSWD or !authenticate from the settings of sudo.";
        Ok(if nobody || sudo.free.iter().any(|c| c == "ALL") {
            Outcome {
                state: State::Bad,
                text: "Any program you start can become administrator without asking you.".into(),
                fix: fix.into(),
            }
        } else if let Some(first) = sudo.free.first() {
            let more = if sudo.free.len() > 1 { format!(" and {} more", sudo.free.len() - 1) } else { String::new() };
            Outcome { state: State::Weak, text: format!("No password is needed for {first}{more}."), fix: fix.into() }
        } else {
            Outcome { state: State::Good, text: "sudo always asks before it gives them.".into(), fix: "".into() }
        })
    }
}

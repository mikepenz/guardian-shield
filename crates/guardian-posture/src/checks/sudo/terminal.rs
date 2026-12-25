use super::sudoers::Sudoers;
use super::time::longest;
use crate::{Check, Mac, Outcome, State};
use std::io;

pub struct SudoTerminal;

impl Check for SudoTerminal {
    fn id(&self) -> &'static str {
        "sudo-terminal"
    }
    fn title(&self) -> &'static str {
        "Administrator rights in other windows"
    }
    fn why(&self) -> &'static str {
        "Otherwise your password in one window also counts for an agent in another."
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let sudo = Sudoers::read(mac)?;
        // The second one is the older name of the same setting.
        let shared = sudo.values("timestamp_type").any(|v| v == "global") || sudo.values("tty_tickets").any(|v| v == "off");
        Ok(if shared && longest(&sudo)? != 0.0 {
            Outcome {
                state: State::Weak,
                text: "Confirming once counts for every window.".into(),
                fix: "Set timestamp_type to tty in the settings of sudo.".into(),
            }
        } else {
            Outcome { state: State::Good, text: "Confirming in one window doesn’t count for the others.".into(), fix: "".into() }
        })
    }
}

use super::sudoers::Sudoers;
use crate::{Check, Mac, Outcome, State};
use std::io;

pub struct SudoTime;

/// Minutes, if nothing else is set.
const DEFAULT: f64 = 5.0;

/// The longest time that sudo stays open for someone, in minutes. Below zero means until the next restart.
pub fn longest(sudo: &Sudoers) -> io::Result<f64> {
    let read =
        |v: &str| if v == "off" { Ok(0.0) } else { v.parse::<f64>().map_err(|_| io::Error::other("timestamp_timeout is not a number")) };
    let all = sudo.values("timestamp_timeout").map(read).collect::<io::Result<Vec<_>>>()?;
    Ok(all.iter().copied().find(|m| *m < 0.0).unwrap_or_else(|| all.iter().copied().reduce(f64::max).unwrap_or(DEFAULT)))
}

impl Check for SudoTime {
    fn id(&self) -> &'static str {
        "sudo-time"
    }
    fn title(&self) -> &'static str {
        "How long administrator rights last"
    }
    fn why(&self) -> &'static str {
        "After you confirm once, sudo asks nobody for a while. An agent in the same terminal can use that time."
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let minutes = longest(&Sudoers::read(mac)?)?;
        let fix = "Set timestamp_timeout to 5 or less in the settings of sudo. With 0 it asks every time.";
        Ok(match minutes {
            m if m < 0.0 => {
                Outcome { state: State::Bad, text: "After one password, sudo asks no more until the next restart.".into(), fix: fix.into() }
            }
            0.0 => Outcome { state: State::Good, text: "sudo asks every time.".into(), fix: "".into() },
            m => Outcome {
                state: if m > DEFAULT { State::Weak } else { State::Good },
                text: format!("sudo asks again after {m} minutes."),
                fix: if m > DEFAULT { fix } else { "" }.into(),
            },
        })
    }
}

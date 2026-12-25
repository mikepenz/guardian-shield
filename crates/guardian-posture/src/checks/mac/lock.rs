use crate::{Check, Mac, Outcome, unclear};
use std::io;

pub struct Lock;

/// Seconds without a password that are still fine.
const LONGEST: u32 = 60;

impl Check for Lock {
    fn id(&self) -> &'static str {
        "mac-lock"
    }
    fn title(&self) -> &'static str {
        "Screen lock"
    }
    fn why(&self) -> &'static str {
        "Whoever sits down at an unlocked Mac can do everything that you can."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.Lock-Screen-Settings.extension")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/sbin/sysadminctl", &["-screenLock", "status"])?.text;
        let fix = "In Lock Screen, require the password right after the display turns off, or after one minute at most.";
        if said.contains("screenLock is off") {
            return Outcome::bad("The screen never asks for your password.", fix);
        }
        if said.contains("delay is immediate") {
            return Outcome::good("The password is needed right after the display turns off.");
        }
        let seconds = said.split_once("delay is ").and_then(|(_, r)| r.split(' ').next()?.parse::<u32>().ok());
        match seconds {
            Some(s) if s <= LONGEST => Outcome::good("The password is needed soon after the display turns off."),
            Some(s) if s < 120 => Outcome::weak(format!("The password is needed only {s} seconds after the display turns off."), fix),
            Some(s) => Outcome::weak(format!("The password is needed only {} minutes after the display turns off.", s / 60), fix),
            None => unclear("the screen lock"),
        }
    }
}

use crate::{Check, Mac, Outcome};
use std::io;

pub struct Login;

impl Check for Login {
    fn id(&self) -> &'static str {
        "mac-login"
    }
    fn title(&self) -> &'static str {
        "Password at startup"
    }
    fn why(&self) -> &'static str {
        "Without it, whoever turns on your Mac is signed in as you."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.Users-Groups-Settings.extension")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/bin/defaults", &["read", "/Library/Preferences/com.apple.loginwindow", "autoLoginUser"])?;
        if said.ok && !said.text.is_empty() {
            Outcome::bad("Your Mac signs in by itself when it starts.", "In Users & Groups, turn off automatic login.")
        } else {
            Outcome::good("Your Mac asks for a password when it starts.")
        }
    }
}

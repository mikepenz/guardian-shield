use crate::{Check, Mac, Outcome, unclear};
use std::io;

pub struct Disk;

impl Check for Disk {
    fn id(&self) -> &'static str {
        "mac-disk"
    }
    fn title(&self) -> &'static str {
        "Disk encryption"
    }
    fn why(&self) -> &'static str {
        "Without it, whoever has your Mac can read everything on it, also without your password."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?FileVault")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/bin/fdesetup", &["status"])?.text;
        match said.as_str() {
            s if s.contains("Decryption in progress") => {
                Outcome::bad("FileVault is being turned off.", "Turn on FileVault in System Settings.")
            }
            s if s.contains("Encryption in progress") => Outcome::good("FileVault is on and still encrypting the disk."),
            s if s.contains("FileVault is On") => Outcome::good("FileVault is on."),
            s if s.contains("FileVault is Off") => Outcome::bad(
                "FileVault is off.",
                "Turn on FileVault in System Settings. Keep the recovery key somewhere else than on this Mac.",
            ),
            _ => unclear("fdesetup"),
        }
    }
}

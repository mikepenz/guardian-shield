use crate::{Check, Mac, Outcome, unclear};
use std::io;

pub struct System;

impl Check for System {
    fn id(&self) -> &'static str {
        "mac-system"
    }
    fn title(&self) -> &'static str {
        "Protection of macOS itself"
    }
    fn why(&self) -> &'static str {
        "It keeps programs from changing macOS, even with administrator rights. This also protects the network extension of Guardian Shield."
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/bin/csrutil", &["status"])?.text;
        let fix = "Start your Mac in recovery mode, open Terminal there, and run: csrutil enable";
        match said.lines().next().unwrap_or_default() {
            s if s.contains("status: enabled") => Outcome::good("System Integrity Protection is on."),
            s if s.contains("status: disabled") => Outcome::bad("System Integrity Protection is off.", fix),
            s if s.contains("Custom Configuration") => Outcome::weak("System Integrity Protection is only partly on.", fix),
            _ => unclear("csrutil"),
        }
    }
}

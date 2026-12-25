use crate::{Check, Mac, Outcome, unclear};
use std::io;

pub struct Firewall;

impl Check for Firewall {
    fn id(&self) -> &'static str {
        "mac-firewall"
    }
    fn title(&self) -> &'static str {
        "Firewall"
    }
    fn why(&self) -> &'static str {
        "Development servers often accept connections from the whole network, for example in a café."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/libexec/ApplicationFirewall/socketfilterfw", &["--getglobalstate"])?.text;
        match said.as_str() {
            s if s.contains("State = 0") => {
                Outcome::weak("The firewall is off.", "Turn on the firewall in System Settings, under Network.")
            }
            s if s.contains("State = 1") || s.contains("State = 2") => Outcome::good("The firewall is on."),
            _ => unclear("the firewall"),
        }
    }
}

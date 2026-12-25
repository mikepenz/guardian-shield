use crate::{Check, Mac, Outcome, unclear};
use std::io;

pub struct Programs;

impl Check for Programs {
    fn id(&self) -> &'static str {
        "mac-programs"
    }
    fn title(&self) -> &'static str {
        "Check of downloaded apps"
    }
    fn why(&self) -> &'static str {
        "macOS then opens only apps that Apple has checked for known malware."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let said = mac.ask("/usr/sbin/spctl", &["--status"])?.text;
        match said.as_str() {
            s if s.contains("assessments enabled") => Outcome::good("Gatekeeper checks apps before they open."),
            s if s.contains("assessments disabled") => Outcome::bad(
                "Gatekeeper is off, so any app can open.",
                "In Privacy & Security, allow only apps from the App Store and known developers.",
            ),
            _ => unclear("spctl"),
        }
    }
}

use crate::{Check, Mac, Outcome};
use std::io;

pub struct Updates;

impl Check for Updates {
    fn id(&self) -> &'static str {
        "mac-updates"
    }
    fn title(&self) -> &'static str {
        "Security updates"
    }
    fn why(&self) -> &'static str {
        "Known holes in macOS are used soon after an update tells about them."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.Software-Update-Settings.extension")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        // A missing entry means that nobody changed it, and then macOS installs them.
        let off = |key: &str| {
            mac.ask("/usr/bin/defaults", &["read", "/Library/Preferences/com.apple.SoftwareUpdate", key]).map(|s| s.ok && s.text == "0")
        };
        if off("CriticalUpdateInstall")? || off("ConfigDataInstall")? {
            Outcome::bad(
                "macOS doesn’t install security updates by itself.",
                "In Software Update, click the info button next to Automatic Updates and turn on security responses and system files.",
            )
        } else if off("AutomaticallyInstallMacOSUpdates")? {
            Outcome::weak(
                "Security updates come by themselves, but new versions of macOS don’t.",
                "In Software Update, click the info button next to Automatic Updates and turn on macOS updates.",
            )
        } else {
            Outcome::good("macOS installs updates by itself.")
        }
    }
}

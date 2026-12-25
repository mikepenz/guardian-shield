use crate::{Check, Mac, Outcome};
use std::io;

pub struct Remote;

const SERVICES: &[(&str, &str)] = &[
    ("com.openssh.sshd", "remote login"),
    ("com.apple.screensharing", "screen sharing"),
    ("com.apple.smbd", "file sharing"),
    ("com.apple.AEServer", "remote Apple events"),
];

impl Check for Remote {
    fn id(&self) -> &'static str {
        "mac-remote"
    }
    fn title(&self) -> &'static str {
        "Access from outside"
    }
    fn why(&self) -> &'static str {
        "Each of them is one more way into this Mac for someone in the same network."
    }
    fn pane(&self) -> Option<&'static str> {
        Some("x-apple.systempreferences:com.apple.Sharing-Settings.extension")
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let mut on = Vec::new();
        for (service, name) in SERVICES {
            // launchctl knows only those that are turned on.
            if mac.ask("/bin/launchctl", &["print", &format!("system/{service}")])?.ok {
                on.push(*name);
            }
        }
        if on.is_empty() {
            Outcome::good("Nobody can sign in to this Mac or open its files from another one.")
        } else {
            Outcome::weak(format!("Turned on: {}.", on.join(", ")), "In Sharing, turn off what you don’t use.")
        }
    }
}

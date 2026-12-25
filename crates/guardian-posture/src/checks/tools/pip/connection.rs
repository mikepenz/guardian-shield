use super::Pip;
use crate::{Check, Mac, Outcome};
use guardian_format::{server, unencrypted};
use std::io;

pub struct PipConnection;

impl Check for PipConnection {
    fn id(&self) -> &'static str {
        "tools-pip-connection"
    }
    fn title(&self) -> &'static str {
        "Certificate checks of pip"
    }
    fn why(&self) -> &'static str {
        "For a trusted host, someone on the network can swap the packages you download."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Pip::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pip = Pip::read(mac)?;
        // A trusted host also works without encryption, so it is judged as such an address. That leaves out this Mac.
        let outside = pip.list("trusted-host").into_iter().find_map(|entry| match server(entry) {
            Some(host) => unencrypted(&format!("http://{host}")).map(str::to_owned),
            None => Some("a server".into()),
        });
        match outside {
            Some(host) => Outcome::bad(
                format!("pip doesn’t verify the certificate of {host} (trusted-host)."),
                "Remove the trusted-host lines from pip.conf in ~/.config/pip, ~/Library/Application Support/pip, ~/.pip or /Library/Application Support/pip.",
            ),
            None => Outcome::good("pip verifies the certificates of the servers it downloads from."),
        }
    }
}

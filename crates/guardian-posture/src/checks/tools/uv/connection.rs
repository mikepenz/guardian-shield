//! Servers for which uv checks no certificate.

use super::{settings, there};
use crate::{Check, Mac, Outcome};
use guardian_format::{list, local, server};
use std::io;

pub struct UvConnection;

impl Check for UvConnection {
    fn id(&self) -> &'static str {
        "tools-uv-connection"
    }
    fn title(&self) -> &'static str {
        "Certificate checks of uv"
    }
    fn why(&self) -> &'static str {
        "For such a host, someone on the network can swap the packages you download."
    }
    fn applies(&self, mac: &Mac) -> bool {
        there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        // uv puts the lists of its files together, so every entry counts.
        let settings = settings(mac)?;
        let hosts = settings.0.iter().filter(|(name, _)| name == "allow-insecure-host").flat_map(|(_, value)| list(value));
        // What cannot be read as a server counts too. This Mac does not.
        let outside = hosts.filter(|h| !h.is_empty()).map(|h| server(h).unwrap_or("a server")).find(|host| !local(host));
        match outside {
            Some(host) => Outcome::bad(
                format!("uv doesn’t verify the certificate of {host} (allow-insecure-host)."),
                "Remove allow-insecure-host from ~/.config/uv/uv.toml or /etc/uv/uv.toml.",
            ),
            None => Outcome::good("uv verifies the certificates of the servers it downloads from."),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_hosts_that_uv_trusts_blindly() {
        let id = "tools-uv-connection";
        for (system, user, wanted) in [
            ("", "", Good),
            ("", "allow-insecure-host = [\"a.test\"]\n", Bad),
            ("", "allow-insecure-host = [\n  \"localhost:8080\",\n  \"https://a.test/simple\",\n]\n", Bad),
            ("", "allow-insecure-host = [\"localhost\", \"127.0.0.1:1\"]\n", Good),
            ("allow-insecure-host = [\"a.test\"]\n", "allow-insecure-host = []\n", Bad),
            ("", "[pip]\nallow-insecure-host = [\"a.test\"]\n", Good),
        ] {
            let me = Person::with(&[("bin/uv", ""), ("etc/uv/uv.toml", system), ("me/.config/uv/uv.toml", user)]);
            let (state, text) = me.check(id).unwrap();
            assert_eq!(state, wanted, "{system}{user}: {text}");
        }
        assert_eq!(Person::with(&[]).check(id), None);
    }
}

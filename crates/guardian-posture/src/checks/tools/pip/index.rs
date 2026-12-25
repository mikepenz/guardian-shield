use super::Pip;
use crate::{Check, Mac, Outcome};
use guardian_format::server;
use std::io;

pub struct PipIndex;

impl Check for PipIndex {
    fn id(&self) -> &'static str {
        "tools-pip-index"
    }
    fn title(&self) -> &'static str {
        "Package indexes of pip"
    }
    fn why(&self) -> &'static str {
        "With several indexes, a public package with the name of a private one can take its place."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Pip::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pip = Pip::read(mac)?;
        let extra = pip.list("extra-index-url");
        let Some(first) = extra.first() else { return Outcome::good("pip takes packages from one index.") };
        let host = server(first).unwrap_or("another server");
        let more = if extra.len() > 1 { format!(" and {} more", extra.len() - 1) } else { String::new() };
        Outcome::weak(
            format!("pip also looks for every package at {host}{more} (extra-index-url)."),
            "Set index-url to one index that serves all your packages, and remove the extra-index-url lines from pip.conf.",
        )
    }
}

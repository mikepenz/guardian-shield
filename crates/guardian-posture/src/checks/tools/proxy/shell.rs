//! Proxies that a shell profile sets for every program started from a terminal.

use super::Proxy;
use crate::Mac;
use guardian_format::{PROFILES, exported};
use std::io;

/// What tools take for their connections with HTTPS. Registries are asked with that.
const NAMES: [&str; 4] = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    let mut found = Vec::new();
    for file in PROFILES {
        let Some(text) = mac.read_home(file)? else { continue };
        for name in NAMES {
            // A comment can follow the value.
            let value = exported(&text, name).and_then(|v| v.split([' ', '\t', ';']).next()).map(|v| v.trim_matches(['"', '\'']));
            found.extend(value.and_then(|v| Proxy::new(format!("{name} in ~/{file}"), v)));
        }
    }
    Ok(found)
}

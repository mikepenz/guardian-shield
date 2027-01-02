//! The settings of uv, from the file of the Mac and then the one of the person.

pub mod age;
pub mod connection;

use super::proxy::Proxy;
use crate::Mac;
use guardian_format::{Settings, toml};
use std::io;

const USER: &str = ".config/uv/uv.toml";
const SYSTEM: &str = "/etc/uv/uv.toml";

/// The file of the Mac first, so a value of the person wins.
fn settings(mac: &Mac) -> io::Result<Settings> {
    let mut all = toml(&mac.read(SYSTEM)?.unwrap_or_default());
    all.0.extend(toml(&mac.read_home(USER)?.unwrap_or_default()).0);
    Ok(all)
}

fn there(mac: &Mac) -> bool {
    mac.program("uv").is_some() || mac.has(USER) || mac.path(SYSTEM.as_ref()).exists()
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    let settings = settings(mac)?;
    Ok(["http-proxy", "https-proxy"].iter().filter_map(|name| Proxy::new("uv", settings.get(name)?)).collect())
}

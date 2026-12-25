//! What a wait before new versions is worth. The same for every tool.

use crate::{Mac, Outcome};
use std::io;

const DAY: f64 = 24.0 * 60.0;

pub fn span(minutes: f64) -> String {
    let (count, unit) = match minutes {
        m if m >= DAY => (m / DAY, "day"),
        m if m >= 60.0 => (m / 60.0, "hour"),
        m => (m.max(1.0), "minute"),
    };
    let count = count.floor();
    format!("{count} {unit}{}", if count == 1.0 { "" } else { "s" })
}

/// The reason for this check, for every tool.
pub const WHY: &str = "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off. If you allow a new version early, the app shows how to get it past this wait too.";

/// What tools for JavaScript do when they are told to install one version.
pub const DIRECT: &str = "It becomes a direct dependency of the project.";

/// `3 days`, as Cargo and uv write it.
pub fn days(mac: &Mac) -> String {
    span(f64::from(mac.wait) * DAY)
}

pub fn minutes(mac: &Mac) -> u32 {
    mac.wait * 24 * 60
}

/// Good if the tool waits at least as long as Guardian Shield does.
pub fn judge(mac: &Mac, tool: &str, minutes: f64, fix: String) -> io::Result<Outcome> {
    if minutes >= f64::from(mac.wait) * DAY {
        Outcome::good(format!("{tool} takes a version only {} after it is published.", span(minutes)))
    } else if minutes > 0.0 {
        Outcome::weak(format!("{tool} waits only {} before it takes a new version, not {}.", span(minutes), days(mac)), fix)
    } else {
        Outcome::weak(format!("{tool} installs versions as soon as they are published."), fix)
    }
}

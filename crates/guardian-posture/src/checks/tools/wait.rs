//! What a wait before new versions is worth. The same for every tool.

use crate::Outcome;
use std::io;

const DAY: f64 = 24.0 * 60.0;

fn span(minutes: f64) -> String {
    let (count, unit) = match minutes {
        m if m >= DAY => (m / DAY, "day"),
        m if m >= 60.0 => (m / 60.0, "hour"),
        m => (m.max(1.0), "minute"),
    };
    let count = count.floor();
    format!("{count} {unit}{}", if count == 1.0 { "" } else { "s" })
}

pub fn judge(tool: &str, minutes: f64, fix: &'static str) -> io::Result<Outcome> {
    if minutes >= DAY {
        Outcome::good(format!("{tool} takes a version only {} after it is published.", span(minutes)))
    } else if minutes > 0.0 {
        Outcome::weak(format!("{tool} waits only {} before it takes a new version.", span(minutes)), fix)
    } else {
        Outcome::weak(format!("{tool} installs versions as soon as they are published."), fix)
    }
}

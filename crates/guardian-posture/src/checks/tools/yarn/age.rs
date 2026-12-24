use super::{super::wait, Yarn};
use crate::{Check, Mac, Outcome};
use std::io;

pub struct YarnAge;

/// A number of minutes, or a number with a unit.
fn minutes(value: &str) -> io::Result<f64> {
    let unit = value.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(value.len());
    let factor = match &value[unit..] {
        "ms" => 1.0 / 60_000.0,
        "s" => 1.0 / 60.0,
        "" | "m" => 1.0,
        "h" => 60.0,
        "d" => 24.0 * 60.0,
        "w" => 7.0 * 24.0 * 60.0,
        _ => f64::NAN,
    };
    let count = value[..unit].parse::<f64>().ok().filter(|_| !factor.is_nan());
    count.map(|c| c * factor).ok_or_else(|| io::Error::other("npmMinimalAgeGate is not a length of time"))
}

impl Check for YarnAge {
    fn id(&self) -> &'static str { "tools-yarn-age" }
    fn title(&self) -> &'static str { "New versions with Yarn" }
    fn why(&self) -> &'static str { "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off." }
    fn applies(&self, mac: &Mac) -> bool { Yarn::current(mac) }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let yarn = Yarn::read(mac)?;
        let fix = "Add the line npmMinimalAgeGate: 4320 to ~/.yarnrc.yml. It needs Yarn 4.10 or newer.";
        match (yarn.settings.get("npmMinimalAgeGate"), yarn.version) {
            (Some(value), _) => wait::judge("Yarn", minutes(value)?, fix),
            // Its own default since version 4.15.
            (None, Some(v)) if v >= (4, 15) => wait::judge("Yarn", 24.0 * 60.0, fix),
            (None, _) => Outcome::weak("npmMinimalAgeGate is not set, and Yarn before 4.15 takes new versions at once.", fix),
        }
    }
}

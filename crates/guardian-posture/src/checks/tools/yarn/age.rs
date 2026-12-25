use super::{super::wait, FILE, Yarn};
use crate::{
    Check, Mac, Outcome,
    early::{Early, Release},
    edit::{Edit, Form},
};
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
    fn id(&self) -> &'static str {
        "tools-yarn-age"
    }
    fn title(&self) -> &'static str {
        "New versions with Yarn"
    }
    fn why(&self) -> &'static str {
        wait::WHY
    }
    fn applies(&self, mac: &Mac) -> bool {
        Yarn::current(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let yarn = Yarn::read(mac)?;
        let fix = format!("Add the line npmMinimalAgeGate: {} to ~/.yarnrc.yml. It needs Yarn 4.10 or newer.", wait::minutes(mac));
        match (yarn.settings.get("npmMinimalAgeGate"), yarn.version) {
            (Some(value), _) => wait::judge(mac, "Yarn", minutes(value)?, fix),
            // Its own default since version 4.15.
            (None, Some(v)) if v >= (4, 15) => wait::judge(mac, "Yarn", 24.0 * 60.0, fix),
            (None, _) => Outcome::weak("npmMinimalAgeGate is not set, and Yarn before 4.15 takes new versions at once.", fix),
        }
    }

    fn early(&self, mac: &Mac, r: &Release) -> io::Result<Option<Early>> {
        let yarn = Yarn::read(mac)?;
        let waits = match yarn.settings.get("npmMinimalAgeGate") {
            Some(value) => minutes(value)? > 0.0,
            None => yarn.version.is_some_and(|v| v >= (4, 15)),
        };
        let code = format!("YARN_NPM_PREAPPROVED_PACKAGES={0} yarn add {0}@{1}", r.package, r.version);
        Ok((r.ecosystem == "npm" && waits).then(|| Early::command("Yarn", code, wait::DIRECT)))
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        // Older ones refuse to start with a setting they do not know.
        if Yarn::read(mac).ok().and_then(|y| y.version).is_none_or(|v| v < (4, 10)) {
            return Vec::new();
        }
        vec![Edit { file: FILE, form: Form::Yaml, name: "npmMinimalAgeGate", value: Some(wait::minutes(mac).to_string()) }]
    }
}

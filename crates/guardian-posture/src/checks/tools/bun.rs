//! Bun. Install scripts of dependencies are off unless a project trusts them, so only the wait is checked.

use super::wait;
use crate::{
    Check, Mac, Outcome,
    early::{Early, Release},
    edit::{Edit, Form},
};
use guardian_format::toml;
use std::io;

const FILE: &str = ".bunfig.toml";

pub struct BunAge;

fn seconds(mac: &Mac) -> io::Result<f64> {
    let settings = toml(&mac.read_home(FILE)?.unwrap_or_default());
    let seconds = settings.get("install.minimumReleaseAge").map(|v| v.replace('_', "").parse::<f64>()).transpose();
    Ok(seconds.map_err(|_| io::Error::other("minimumReleaseAge is not a number"))?.unwrap_or(0.0))
}

impl Check for BunAge {
    fn id(&self) -> &'static str {
        "tools-bun-age"
    }
    fn title(&self) -> &'static str {
        "New versions with Bun"
    }
    fn why(&self) -> &'static str {
        wait::WHY
    }
    fn applies(&self, mac: &Mac) -> bool {
        mac.has(FILE) || mac.program("bun").is_some()
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let seconds = seconds(mac)?;
        wait::judge(
            mac,
            "Bun",
            seconds / 60.0,
            format!("In ~/.bunfig.toml, add minimumReleaseAge = {} under [install]. It needs Bun 1.3 or newer.", wait::minutes(mac) * 60),
        )
    }

    fn early(&self, mac: &Mac, r: &Release) -> io::Result<Option<Early>> {
        let code = format!("bun add {}@{} --minimum-release-age=0", r.package, r.version);
        Ok((r.ecosystem == "npm" && seconds(mac)? > 0.0).then(|| Early::command("Bun", code, wait::DIRECT)))
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        vec![Edit {
            file: FILE,
            form: Form::Toml("install"),
            name: "minimumReleaseAge",
            value: Some((wait::minutes(mac) * 60).to_string()),
        }]
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_how_long_bun_waits() {
        for (text, wanted) in [
            ("", Weak),
            ("[install]\nminimumReleaseAge = 604_800 # 7 days\n", Good),
            ("install.minimumReleaseAge = 60\n", Weak),
            ("minimumReleaseAge = 259200\n", Weak),
            ("[install]\nminimumReleaseAge = \"x\"\n", Unknown),
        ] {
            assert_eq!(Person::with(&[("me/.bunfig.toml", text)]).check("tools-bun-age").unwrap().0, wanted, "{text}");
        }
    }
}

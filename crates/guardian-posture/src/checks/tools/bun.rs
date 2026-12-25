//! Bun. Install scripts of dependencies are off unless a project trusts them, so only the wait is checked.

use super::wait;
use crate::{Check, Mac, Outcome, edit::{Edit, Form}};
use guardian_format::toml;
use std::io;

const FILE: &str = ".bunfig.toml";

pub struct BunAge;

impl Check for BunAge {
    fn id(&self) -> &'static str { "tools-bun-age" }
    fn title(&self) -> &'static str { "New versions with Bun" }
    fn why(&self) -> &'static str { "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off." }
    fn applies(&self, mac: &Mac) -> bool { mac.has(FILE) || mac.program("bun").is_some() }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let settings = toml(&mac.read_home(FILE)?.unwrap_or_default());
        // In seconds.
        let seconds = settings.get("install.minimumReleaseAge").map(|v| v.replace('_', "").parse::<f64>()).transpose();
        let seconds = seconds.map_err(|_| io::Error::other("minimumReleaseAge is not a number"))?.unwrap_or(0.0);
        wait::judge("Bun", seconds / 60.0, "In ~/.bunfig.toml, add minimumReleaseAge = 259200 under [install]. It needs Bun 1.3 or newer.")
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        vec![Edit { file: FILE, form: Form::Toml("install"), name: "minimumReleaseAge", value: Some("259200") }]
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_how_long_bun_waits() {
        for (text, wanted) in [("", Weak), ("[install]\nminimumReleaseAge = 259_200 # 3 days\n", Good), ("install.minimumReleaseAge = 60\n", Weak), ("minimumReleaseAge = 259200\n", Weak), ("[install]\nminimumReleaseAge = \"x\"\n", Unknown)] {
            assert_eq!(Person::with(&[("me/.bunfig.toml", text)]).check("tools-bun-age").unwrap().0, wanted, "{text}");
        }
    }
}

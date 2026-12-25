use super::Npm;
use crate::{Check, Mac, Outcome};
use std::io;

pub struct NpmVersion;

impl Check for NpmVersion {
    fn id(&self) -> &'static str {
        "tools-npm-version"
    }
    fn title(&self) -> &'static str {
        "Version of npm"
    }
    fn why(&self) -> &'static str {
        "Before version 12, npm runs the install scripts of every dependency without asking."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Npm::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let npm = Npm::read(mac)?;
        let (major, _) = npm.version.ok_or_else(|| io::Error::other("the version of npm could not be read"))?;
        if major >= 12 {
            Outcome::good(format!("npm {major} runs install scripts of dependencies only after you approve them."))
        } else if npm.settings.on("ignore-scripts") {
            Outcome::good(format!("npm {major} is old, but install scripts are turned off."))
        } else {
            Outcome::weak(
                format!("npm {major} runs the install scripts of every dependency."),
                "Update to npm 12 or newer, or add the line ignore-scripts=true to ~/.npmrc.",
            )
        }
    }
}

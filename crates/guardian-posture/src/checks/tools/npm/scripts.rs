use super::Npm;
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use std::io;

pub struct NpmScripts;

impl Check for NpmScripts {
    fn id(&self) -> &'static str {
        "tools-npm-scripts"
    }
    fn title(&self) -> &'static str {
        "Install scripts with npm"
    }
    fn why(&self) -> &'static str {
        "An install script can run any program on this Mac as soon as a package is installed."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Npm::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let npm = Npm::read(mac)?;
        if npm.settings.on("ignore-scripts") {
            Outcome::good("npm runs no install scripts.")
        } else if npm.settings.on("dangerously-allow-all-scripts") {
            Outcome::bad(
                "Every dependency may run install scripts (dangerously-allow-all-scripts).",
                "Remove the line dangerously-allow-all-scripts=true from ~/.npmrc or the global npmrc (npm config get globalconfig shows it).",
            )
        } else {
            Outcome::good("No setting lets every install script run.")
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        vec![Edit { file: ".npmrc", form: Form::Npmrc, name: "dangerously-allow-all-scripts", value: None }]
    }
}

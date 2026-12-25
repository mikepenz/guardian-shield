use super::{super::wait, Npm};
use crate::{Check, Mac, Outcome, edit::{Edit, Form}};
use std::io;

pub struct NpmAge;

impl Check for NpmAge {
    fn id(&self) -> &'static str { "tools-npm-age" }
    fn title(&self) -> &'static str { "New versions with npm" }
    fn why(&self) -> &'static str { "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off." }
    fn applies(&self, mac: &Mac) -> bool { Npm::there(mac) }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let npm = Npm::read(mac)?;
        // In days.
        let days = npm.settings.get("min-release-age").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        match npm.version {
            Some((major, minor)) if days > 0.0 && (major, minor) < (11, 10) => {
                Outcome::weak(format!("npm {major}.{minor} ignores min-release-age."), "Update to npm 11.10 or newer.")
            }
            _ => wait::judge("npm", days * 24.0 * 60.0, "Add the line min-release-age=3 to ~/.npmrc. It needs npm 11.10 or newer."),
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        vec![Edit { file: ".npmrc", form: Form::Npmrc, name: "min-release-age", value: Some("3") }]
    }
}

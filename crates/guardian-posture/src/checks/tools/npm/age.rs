use super::{super::wait, Npm};
use crate::{
    Check, Mac, Outcome,
    early::{Early, Release},
    edit::{Edit, Form},
};
use std::io;

pub struct NpmAge;

fn days(npm: &Npm) -> f64 {
    npm.settings.get("min-release-age").and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

impl Check for NpmAge {
    fn id(&self) -> &'static str {
        "tools-npm-age"
    }
    fn title(&self) -> &'static str {
        "New versions with npm"
    }
    fn why(&self) -> &'static str {
        wait::WHY
    }
    fn applies(&self, mac: &Mac) -> bool {
        Npm::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let npm = Npm::read(mac)?;
        let days = days(&npm);
        match npm.version {
            Some((major, minor)) if days > 0.0 && (major, minor) < (11, 10) => {
                Outcome::weak(format!("npm {major}.{minor} ignores min-release-age."), "Update to npm 11.10 or newer.")
            }
            _ => wait::judge(
                mac,
                "npm",
                days * 24.0 * 60.0,
                format!("Add the line min-release-age={} to ~/.npmrc. It needs npm 11.10 or newer.", mac.wait),
            ),
        }
    }

    fn early(&self, mac: &Mac, r: &Release) -> io::Result<Option<Early>> {
        let npm = Npm::read(mac)?;
        if r.ecosystem != "npm" || days(&npm) <= 0.0 || npm.version.is_none_or(|v| v < (11, 10)) {
            return Ok(None);
        }
        let around =
            if npm.version >= Some((12, 0)) { format!("--min-release-age-exclude={}", r.package) } else { "--min-release-age=0".into() };
        Ok(Some(Early::command("npm", format!("npm install {}@{} {around}", r.package, r.version), wait::DIRECT)))
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        vec![Edit { file: ".npmrc", form: Form::Npmrc, name: "min-release-age", value: Some(mac.wait.to_string()) }]
    }
}

use super::{super::wait, NEW, OLD, Pnpm};
use crate::{Check, Mac, Outcome, edit::{Edit, Form}};
use std::io;

pub struct PnpmAge;

impl Check for PnpmAge {
    fn id(&self) -> &'static str { "tools-pnpm-age" }
    fn title(&self) -> &'static str { "New versions with pnpm" }
    fn why(&self) -> &'static str { wait::WHY }
    fn applies(&self, mac: &Mac) -> bool { Pnpm::there(mac) }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pnpm = Pnpm::read(mac)?;
        let fix = if pnpm.old() {
            format!("Add the line minimum-release-age={} to ~/Library/Preferences/pnpm/rc. It needs pnpm 10.16 or newer.", wait::minutes(mac))
        } else {
            format!("Add the line minimumReleaseAge: {} to ~/Library/Preferences/pnpm/config.yaml.", wait::minutes(mac))
        };
        // In minutes.
        let set = pnpm.settings.get("minimumReleaseAge").map(str::parse::<f64>).transpose();
        let set = set.map_err(|_| io::Error::other("minimumReleaseAge is not a number"))?;
        match (set, pnpm.version) {
            (Some(_), Some((10, minor @ ..16))) => Outcome::weak(format!("pnpm 10.{minor} ignores minimumReleaseAge."), fix),
            (Some(minutes), _) => wait::judge(mac, "pnpm", minutes, fix),
            // Its own default since version 11.
            (None, Some((11.., _))) => wait::judge(mac, "pnpm", 24.0 * 60.0, fix),
            (None, None) => Outcome::weak("minimumReleaseAge is not set, and the version of pnpm could not be read.", fix),
            (None, _) => wait::judge(mac, "pnpm", 0.0, fix),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        // Without the version there is no telling which file counts.
        match Pnpm::read(mac) {
            Ok(p) if p.version.is_none() => Vec::new(),
            Ok(p) if p.old() => vec![Edit { file: OLD, form: Form::Npmrc, name: "minimum-release-age", value: Some(wait::minutes(mac).to_string()) }],
            Ok(_) => vec![Edit { file: NEW, form: Form::Yaml, name: "minimumReleaseAge", value: Some(wait::minutes(mac).to_string()) }],
            Err(_) => Vec::new(),
        }
    }
}

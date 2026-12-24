use super::{super::wait, Pnpm};
use crate::{Check, Mac, Outcome};
use std::io;

pub struct PnpmAge;

impl Check for PnpmAge {
    fn id(&self) -> &'static str { "tools-pnpm-age" }
    fn title(&self) -> &'static str { "New versions with pnpm" }
    fn why(&self) -> &'static str { "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off." }
    fn applies(&self, mac: &Mac) -> bool { Pnpm::there(mac) }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pnpm = Pnpm::read(mac)?;
        let fix = if pnpm.old() {
            "Add the line minimum-release-age=4320 to ~/Library/Preferences/pnpm/rc. It needs pnpm 10.16 or newer."
        } else {
            "Add the line minimumReleaseAge: 4320 to ~/Library/Preferences/pnpm/config.yaml."
        };
        // In minutes.
        let set = pnpm.settings.get("minimumReleaseAge").map(str::parse::<f64>).transpose();
        let set = set.map_err(|_| io::Error::other("minimumReleaseAge is not a number"))?;
        match (set, pnpm.version) {
            (Some(_), Some((10, minor @ ..16))) => Outcome::weak(format!("pnpm 10.{minor} ignores minimumReleaseAge."), fix),
            (Some(minutes), _) => wait::judge("pnpm", minutes, fix),
            // Its own default since version 11.
            (None, Some((11.., _))) => wait::judge("pnpm", 24.0 * 60.0, fix),
            (None, None) => Outcome::weak("minimumReleaseAge is not set, and the version of pnpm could not be read.", fix),
            (None, _) => wait::judge("pnpm", 0.0, fix),
        }
    }
}

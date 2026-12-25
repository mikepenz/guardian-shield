use super::{NEW, OLD, Pnpm};
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use std::io;

pub struct PnpmScripts;

impl Check for PnpmScripts {
    fn id(&self) -> &'static str {
        "tools-pnpm-scripts"
    }
    fn title(&self) -> &'static str {
        "Install scripts with pnpm"
    }
    fn why(&self) -> &'static str {
        "An install script can run any program on this Mac as soon as a package is installed."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Pnpm::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let pnpm = Pnpm::read(mac)?;
        if pnpm.settings.on("ignoreScripts") {
            Outcome::good("pnpm runs no install scripts.")
        } else if pnpm.settings.on("dangerouslyAllowAllBuilds") {
            let fix = if pnpm.old() {
                "Remove the line dangerously-allow-all-builds=true from ~/Library/Preferences/pnpm/rc and ~/.npmrc."
            } else {
                "Remove the line dangerouslyAllowAllBuilds: true from ~/Library/Preferences/pnpm/config.yaml."
            };
            Outcome::bad("Every dependency may run install scripts (dangerouslyAllowAllBuilds).", fix)
        } else if let Some((major @ ..=9, _)) = pnpm.version {
            Outcome::weak(format!("pnpm {major} runs the install scripts of every dependency."), "Update to pnpm 10 or newer.")
        } else {
            Outcome::good("No setting lets every install script run.")
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        match Pnpm::read(mac) {
            Ok(p) if p.old() => {
                [OLD, ".npmrc"].map(|file| Edit { file, form: Form::Npmrc, name: "dangerously-allow-all-builds", value: None }).into()
            }
            _ => vec![Edit { file: NEW, form: Form::Yaml, name: "dangerouslyAllowAllBuilds", value: None }],
        }
    }
}

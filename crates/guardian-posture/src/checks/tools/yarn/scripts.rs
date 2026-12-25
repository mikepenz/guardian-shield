use super::{FILE, Yarn};
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use std::io;

pub struct YarnScripts;

/// Version 1 has a file and a name of its own for this.
fn classic(mac: &Mac) -> io::Result<Outcome> {
    let off = mac.read_home(".yarnrc")?.is_some_and(|text| {
        let unquoted = |w: &str| w.trim_matches('"').to_owned();
        let last = text
            .lines()
            .filter_map(|l| l.trim().split_once([' ', '\t']))
            .rfind(|(n, _)| unquoted(n).trim_start_matches("--install.") == "ignore-scripts");
        last.is_some_and(|(_, v)| unquoted(v.trim()) == "true")
    });
    if off {
        Outcome::good("Yarn runs no install scripts.")
    } else {
        Outcome::weak("Yarn 1 runs the install scripts of every dependency.", "Add the line ignore-scripts true to ~/.yarnrc.")
    }
}

impl Check for YarnScripts {
    fn id(&self) -> &'static str {
        "tools-yarn-scripts"
    }
    fn title(&self) -> &'static str {
        "Install scripts with Yarn"
    }
    fn why(&self) -> &'static str {
        "An install script can run any program on this Mac as soon as a package is installed."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Yarn::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let yarn = Yarn::read(mac)?;
        match (yarn.settings.get("enableScripts"), yarn.version) {
            (Some("true"), _) => Outcome::bad(
                "Yarn runs the install scripts of every dependency (enableScripts).",
                "Change the line to enableScripts: false in ~/.yarnrc.yml.",
            ),
            (_, Some((1, _))) => classic(mac),
            (Some("false"), _) => Outcome::good("Yarn runs no install scripts of dependencies."),
            // Its own default since version 4.14.
            (_, Some(v)) if v >= (4, 14) => Outcome::good("Yarn runs no install scripts of dependencies."),
            _ => Outcome::weak(
                "enableScripts is not set, and Yarn before 4.14 runs install scripts.",
                "Add the line enableScripts: false to ~/.yarnrc.yml.",
            ),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        match Yarn::read(mac) {
            Ok(y) if y.version.is_some_and(|v| v.0 == 1) && y.settings.get("enableScripts") != Some("true") => {
                vec![Edit { file: ".yarnrc", form: Form::Words, name: "ignore-scripts", value: Some("true".into()) }]
            }
            _ => vec![Edit { file: FILE, form: Form::Yaml, name: "enableScripts", value: Some("false".into()) }],
        }
    }
}

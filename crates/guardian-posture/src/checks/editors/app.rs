//! An editor that is an app of the kind of VS Code: where it is, which version, and what the person has set.

use crate::Mac;
use guardian_format::jsonc;
use serde_json::{Map, Value};
use std::{io, path::PathBuf};

/// Settings files are written by hand, so they stay far below this.
const MOST: u64 = 4 << 20;

pub struct App {
    /// The names that the folder of the app can have in the folder of apps.
    pub bundles: &'static [&'static str],
    /// What the app calls itself, which tells it apart from others that bring a program of the same name.
    pub short: &'static str,
    /// The program that a person can put on their path.
    pub program: &'static str,
    /// The settings of the person, in the home folder. Only this file, of the default profile, holds the ones that count
    /// for the whole app.
    pub settings: &'static str,
}

impl App {
    /// The folder with the code of the app.
    fn code(&self, mac: &Mac) -> Option<PathBuf> {
        const INSIDE: &str = "Contents/Resources/app";
        let folders = [Some(PathBuf::from("/Applications")), mac.home("Applications")];
        let apps = folders.into_iter().flatten().flat_map(|f| self.bundles.iter().map(move |b| f.join(b).join(INSIDE)));
        let usual = apps.map(|p| mac.path(&p)).find(|p| p.is_dir());
        // Somewhere else, if its program is on the path. That is a file in this folder.
        usual.or_else(|| {
            let program = mac.program(self.program)?;
            let folder = program.ancestors().find(|a| a.ends_with(INSIDE))?;
            (said(folder, "product.json", "nameShort")? == self.short).then(|| folder.to_owned())
        })
    }

    pub fn there(&self, mac: &Mac) -> bool {
        self.code(mac).is_some()
    }

    /// Major and minor. An error if it cannot be read.
    pub fn version(&self, mac: &Mac) -> io::Result<(u32, u32)> {
        let read = || {
            let version = said(&self.code(mac)?, "package.json", "version")?;
            let mut parts = version.split(['.', '-']).map(str::parse);
            Some((parts.next()?.ok()?, parts.next()?.ok()?))
        };
        read().ok_or_else(|| io::Error::other(format!("the version of {} could not be read", self.short)))
    }

    /// Whether the folder that holds the settings is there, as it is once the editor has run.
    pub fn has_settings_folder(&self, mac: &Mac) -> bool {
        mac.home(self.settings).and_then(|file| Some(mac.path(file.parent()?).is_dir())).unwrap_or(false)
    }

    /// What the person has set. Empty without a file.
    pub fn settings(&self, mac: &Mac) -> io::Result<Map<String, Value>> {
        let broken = || io::Error::other(format!("{} is not a settings file that can be read", self.settings));
        let Some(file) = mac.home(self.settings) else { return Ok(Map::new()) };
        let Some(text) = mac.read_most(&file, MOST)? else { return Ok(Map::new()) };
        if jsonc::Document::new(&text).json().trim().is_empty() {
            return Ok(Map::new());
        }
        match jsonc::parse(&text).map_err(|_| broken())? {
            Value::Object(all) => Ok(all),
            _ => Err(broken()),
        }
    }
}

/// A text entry of one of the files of an app, which is where it really is.
fn said(folder: &std::path::Path, file: &str, name: &str) -> Option<String> {
    let text = crate::read(&folder.join(file)).ok()??;
    let all: Value = serde_json::from_str(&text).ok()?;
    Some(all.get(name)?.as_str()?.to_owned())
}

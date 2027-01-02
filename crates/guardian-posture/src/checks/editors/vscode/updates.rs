//! Extensions that update themselves, and how long a new version waits before they do.

use super::{APP, set};
use crate::{Check, Mac, Outcome, edit::Edit, unclear};
use serde_json::Value;
use std::io;

pub struct Updates;

const DELAY: &str = "extensions.autoUpdateDelay";
/// The first version with the delay.
const SINCE: (u32, u32) = (1, 125);

impl Check for Updates {
    fn id(&self) -> &'static str {
        "editors-vscode-updates"
    }
    fn title(&self) -> &'static str {
        "Extension updates of VS Code"
    }
    fn why(&self) -> &'static str {
        "An extension can do what you can do on this Mac. Most harmful updates are removed within days, so waiting keeps them away."
    }
    fn caveat(&self) -> &'static str {
        "Updates that fix a security problem arrive later too. You can still update an extension by hand."
    }
    fn applies(&self, mac: &Mac) -> bool {
        APP.there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let all = APP.settings(mac)?;
        let version = APP.version(mac);
        // `false` and `off` mean off in every version that has them, and so does the choice of single extensions.
        let auto = all.get("extensions.autoUpdate");
        if auto == Some(&Value::Bool(false)) || matches!(auto.and_then(Value::as_str), Some("off" | "onlySelectedExtensions")) {
            return Outcome::good("VS Code does not update extensions by itself.");
        }
        let days = mac.wait;
        let span = format!("{days} day{}", if days == 1 { "" } else { "s" });
        if version? < SINCE {
            return Outcome::weak(
                format!("This VS Code cannot make an extension update wait {span}."),
                "Update VS Code to 1.125 or newer.",
            );
        }
        let fix = format!("Set \"{DELAY}\": {} in the settings of VS Code.", days * 24);
        match all.get(DELAY).map(Value::as_f64) {
            // Its own default is some hours.
            None => Outcome::weak("VS Code installs an extension update only a few hours after it is published.", fix),
            Some(Some(hours)) if hours >= f64::from(days * 24) => Outcome::good(format!(
                "VS Code installs an extension update only {span} or more after it is published. Publishers that VS Code trusts are not delayed."
            )),
            Some(Some(_)) => Outcome::weak(format!("VS Code waits less than {span} before it installs an extension update."), fix),
            Some(None) => unclear(DELAY),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        // Older ones do not know the setting.
        match APP.version(mac) {
            Ok(v) if v >= SINCE => set(DELAY, (mac.wait * 24).to_string()),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_how_long_an_update_waits() {
        let id = "editors-vscode-updates";
        for (version, settings, wanted) in [
            ("1.151.1", "", Weak),
            ("1.151.1", "// only a comment\n", Weak),
            ("1.151.1", "{\"extensions.autoUpdateDelay\": 12}", Weak),
            ("1.151.1", "{\"extensions.autoUpdateDelay\": 168}", Good),
            ("1.151.1", "{\"extensions.autoUpdateDelay\": 500,}", Good),
            ("1.151.1", "{\"extensions.autoUpdateDelay\": \"168\"}", Unknown),
            ("1.151.1", "{\"extensions.autoUpdate\": \"off\"}", Good),
            ("1.151.1", "{\"extensions.autoUpdate\": \"on\"}", Weak),
            ("1.151.1", "{\"extensions.autoUpdate\": false}", Good),
            ("1.124.0", "{\"extensions.autoUpdateDelay\": 168}", Weak),
            ("1.90.0", "{\"extensions.autoUpdate\": false}", Good),
            ("1.90.0", "{\"extensions.autoUpdate\": \"onlyEnabledExtensions\"}", Weak),
            ("x", "", Unknown),
            ("1.151.1", "not json", Unknown),
            ("1.151.1", "[]", Unknown),
        ] {
            let package = format!(r#"{{"version": "{version}"}}"#);
            let me = Person::with(&[
                ("me/Applications/Visual Studio Code.app/Contents/Resources/app/package.json", &package),
                ("me/Library/Application Support/Code/User/settings.json", settings),
            ]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{version} {settings}");
        }
    }

    #[test]
    fn finds_the_app_through_its_program_and_tells_it_from_others() {
        let id = "editors-vscode-updates";
        let with = |short: &str| {
            let product = format!(r#"{{"nameShort": "{short}"}}"#);
            Person::with(&[
                ("bin/code", "->../tools/Editor.app/Contents/Resources/app/bin/code"),
                ("tools/Editor.app/Contents/Resources/app/bin/code", ""),
                ("tools/Editor.app/Contents/Resources/app/product.json", &product),
                ("tools/Editor.app/Contents/Resources/app/package.json", r#"{"version": "1.151.1"}"#),
            ])
            .check(id)
        };
        assert_eq!(with("Code").unwrap().0, Weak);
        assert_eq!(with("Cursor"), None);
    }
}

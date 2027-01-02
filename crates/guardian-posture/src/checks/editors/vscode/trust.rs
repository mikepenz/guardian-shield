//! Workspace Trust, which keeps a folder from running code until the person trusts it.

use super::{APP, set};
use crate::{Check, Mac, Outcome, edit::Edit};
use serde_json::Value;
use std::io;

pub struct Trust;

const NAME: &str = "security.workspace.trust.enabled";

impl Check for Trust {
    fn id(&self) -> &'static str {
        "editors-vscode-trust"
    }
    fn title(&self) -> &'static str {
        "Workspace Trust in VS Code"
    }
    fn why(&self) -> &'static str {
        "Without it, every folder you open can run code through tasks, debugging and extensions, without a question."
    }
    fn caveat(&self) -> &'static str {
        "A folder that you have not trusted opens in restricted mode: no tasks, no debugging, and some extensions are off or limited until you trust it."
    }
    fn applies(&self, mac: &Mac) -> bool {
        APP.there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        // On unless it is turned off.
        if APP.settings(mac)?.get(NAME) == Some(&Value::Bool(false)) {
            Outcome::bad(
                "Workspace Trust is off, so VS Code trusts every folder.",
                format!("Set \"{NAME}\": true in the settings of VS Code."),
            )
        } else {
            Outcome::good("VS Code asks before it trusts a folder.")
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        set(NAME, "true")
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_trust_that_is_turned_off() {
        let id = "editors-vscode-trust";
        for (settings, wanted) in [
            ("", Good),
            ("{\"security.workspace.trust.enabled\": true}", Good),
            ("{\"security.workspace.trust.enabled\": false}", Bad),
            ("// \"security.workspace.trust.enabled\": false\n{}", Good),
        ] {
            let me = Person::with(&[
                ("Applications/Visual Studio Code.app/Contents/Resources/app/package.json", r#"{"version": "1.151.1"}"#),
                ("me/Library/Application Support/Code/User/settings.json", settings),
            ]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{settings}");
        }
    }
}

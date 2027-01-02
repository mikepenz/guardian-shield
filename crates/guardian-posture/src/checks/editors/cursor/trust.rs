//! Workspace Trust, which Cursor has turned off unless the person turns it on.

use super::{APP, set, settings};
use crate::{Check, Mac, Outcome, edit::Edit};
use serde_json::Value;
use std::io;

pub struct Trust;

const NAME: &str = "security.workspace.trust.enabled";

impl Check for Trust {
    fn id(&self) -> &'static str {
        "editors-cursor-trust"
    }
    fn title(&self) -> &'static str {
        "Workspace Trust in Cursor (Grok Build)"
    }
    fn why(&self) -> &'static str {
        "Without it, every folder you open can run code through tasks, debugging and extensions, without a question."
    }
    fn caveat(&self) -> &'static str {
        "In a folder that you have not trusted, Cursor’s AI features are limited or do not work, and tasks, debugging and some extensions are off until you trust it."
    }
    fn applies(&self, mac: &Mac) -> bool {
        APP.there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        // Off unless it is turned on.
        if settings(mac)?.get(NAME) == Some(&Value::Bool(true)) {
            Outcome::good("Cursor asks before it trusts a folder.")
        } else {
            Outcome::weak(
                "Workspace Trust is not turned on, so Cursor trusts every folder.",
                format!("Set \"{NAME}\": true in the settings of Cursor."),
            )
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
    fn wants_trust_turned_on() {
        let id = "editors-cursor-trust";
        for (settings, wanted) in [
            ("", Weak),
            ("{\"security.workspace.trust.enabled\": false}", Weak),
            ("{\"security.workspace.trust.enabled\": true}", Good),
            ("// \"security.workspace.trust.enabled\": true\n{}", Weak),
        ] {
            let me = Person::with(&[
                ("Applications/Cursor.app/Contents/Resources/app/package.json", "{}"),
                ("me/Library/Application Support/Cursor/User/settings.json", settings),
            ]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{settings}");
        }
    }
}

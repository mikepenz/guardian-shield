//! Tasks of a folder that run as soon as the folder is opened.

use super::{APP, set};
use crate::{Check, Mac, Outcome, edit::Edit};
use serde_json::Value;
use std::io;

pub struct Tasks;

const NAME: &str = "task.allowAutomaticTasks";

impl Check for Tasks {
    fn id(&self) -> &'static str {
        "editors-vscode-tasks"
    }
    fn title(&self) -> &'static str {
        "Automatic tasks in VS Code"
    }
    fn why(&self) -> &'static str {
        "A repository can bring a task that runs any program when its folder is opened, such as one sent to you as a coding test."
    }
    fn caveat(&self) -> &'static str {
        "Tasks of a folder no longer start by themselves. You can still run them."
    }
    fn applies(&self, mac: &Mac) -> bool {
        APP.there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let all = APP.settings(mac)?;
        let fix = format!("Set \"{NAME}\": \"off\" in the settings of VS Code.");
        match all.get(NAME) {
            Some(value) if value.as_str() == Some("on") => {
                Outcome::bad("VS Code runs a folder’s tasks as soon as you open a folder that you trust.", fix)
            }
            Some(value) if value == &Value::from("off") => Outcome::good("VS Code runs no task of a folder by itself."),
            // Its own default since version 1.109. Before that it was `on`.
            None if APP.version(mac)? < (1, 109) => {
                Outcome::weak("This VS Code runs a folder’s tasks by itself in a folder that you trust.", fix)
            }
            _ => Outcome::good(
                "VS Code does not run a folder’s tasks by itself unless you allow it. If it asks, “Allow” allows it for every folder you trust.",
            ),
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        set(NAME, "\"off\"")
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_tasks_that_start_by_themselves() {
        let id = "editors-vscode-tasks";
        for (version, settings, wanted) in [
            ("1.151.1", "", Good),
            ("1.109.0", "", Good),
            ("1.108.2", "", Weak),
            ("1.108.2", "{\"task.allowAutomaticTasks\": \"off\"}", Good),
            ("1.151.1", "{\"task.allowAutomaticTasks\": \"on\"}", Bad),
            ("x", "{\"task.allowAutomaticTasks\": \"on\"}", Bad),
            ("x", "", Unknown),
            // Only the outer entry is the setting.
            ("1.151.1", "{\"a\": {\"task.allowAutomaticTasks\": \"on\"}}", Good),
        ] {
            let package = format!(r#"{{"version": "{version}"}}"#);
            let me = Person::with(&[
                ("Applications/Visual Studio Code.app/Contents/Resources/app/package.json", &package),
                ("me/Library/Application Support/Code/User/settings.json", settings),
            ]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{version} {settings}");
        }
    }
}

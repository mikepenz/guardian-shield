//! Tasks of a folder that run as soon as the folder is opened.

use super::{APP, set, settings};
use crate::{Check, Mac, Outcome, edit::Edit};
use serde_json::Value;
use std::io;

pub struct Tasks;

const NAME: &str = "task.allowAutomaticTasks";

impl Check for Tasks {
    fn id(&self) -> &'static str {
        "editors-cursor-tasks"
    }
    fn title(&self) -> &'static str {
        "Automatic tasks in Cursor (Grok Build)"
    }
    fn why(&self) -> &'static str {
        "A repository can bring a task that runs any program when its folder is opened, such as one sent to you as a coding test."
    }
    fn caveat(&self) -> &'static str {
        "Tasks of a folder should then no longer start by themselves. You can still run them."
    }
    fn applies(&self, mac: &Mac) -> bool {
        APP.there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let all = settings(mac)?;
        let fix = format!("Set \"{NAME}\": \"off\" in the settings of Cursor.");
        match all.get(NAME) {
            Some(value) if value.as_str() == Some("on") => {
                Outcome::bad("Cursor is set to run a folder’s tasks as soon as you open it.", fix)
            }
            Some(value) if value == &Value::from("off") => Outcome::good("Cursor is set to run no task of a folder by itself."),
            // What it does then depends on the version of VS Code that it is built on, which is not known here.
            _ => Outcome::weak("Cursor is not set to keep a folder’s tasks from starting by themselves.", fix),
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
    fn wants_automatic_tasks_turned_off_by_name() {
        let id = "editors-cursor-tasks";
        let app = "Applications/Cursor.app/Contents/Resources/app/package.json";
        for (settings, wanted) in [
            ("", Weak),
            ("{}", Weak),
            ("{\"task.allowAutomaticTasks\": \"off\"}", Good),
            ("{\"task.allowAutomaticTasks\": \"on\"}", Bad),
            ("{", Unknown),
        ] {
            let me = Person::with(&[(app, "{}"), ("me/Library/Application Support/Cursor/User/settings.json", settings)]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{settings}");
        }
        let (state, text) = Person::with(&[(app, "{}")]).check(id).unwrap();
        assert!(state == Unknown && text.contains("not found"), "{text}");
        assert_eq!(Person::with(&[("me/Library/Application Support/Cursor/User/settings.json", "{}")]).check(id), None);
        // The name of the app in a new install.
        let renamed = Person::with(&[
            ("me/Applications/Grok Build.app/Contents/Resources/app/package.json", "{}"),
            ("me/Library/Application Support/Cursor/User/settings.json", "{}"),
        ]);
        assert_eq!(renamed.check(id).unwrap().0, Weak);
        // Another app of that name, which is not built like this one.
        assert_eq!(Person::with(&[("Applications/Grok Build.app/Contents/Info.plist", "")]).check(id), None);
    }
}

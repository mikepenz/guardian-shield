//! How the editors of a person treat code that others wrote: extensions that update themselves, and folders that run
//! programs when they are opened. Reads the settings files and starts no editor.
//!
//! Each editor describes itself in a folder of its own, with one file for each check. Texts name settings, never other
//! content of a file.

mod app;
mod cursor;
mod vscode;

use crate::Group;

pub const GROUP: Group = Group {
    id: "editors",
    checks: &[&vscode::updates::Updates, &vscode::tasks::Tasks, &vscode::trust::Trust, &cursor::tasks::Tasks, &cursor::trust::Trust],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Mac, look,
        testing::{Person, fixed},
    };

    const CODE: &str = "Applications/Visual Studio Code.app/Contents/Resources/app/package.json";
    const SETTINGS: &str = "Library/Application Support/Code/User/settings.json";
    const CURSOR: &str = "Applications/Cursor.app/Contents/Resources/app/package.json";
    const CURSOR_SETTINGS: &str = "Library/Application Support/Cursor/User/settings.json";

    #[test]
    fn looks_only_at_editors_that_are_there() {
        assert!(look(&Mac::this(), GROUP).iter().all(|f| f.group == "editors"));
        let me = Person::with(&[("me/Library/Application Support/Code/User/settings.json", "{}")]);
        assert!(look(&me.mac(), GROUP).is_empty(), "settings that an editor left behind");
    }

    #[test]
    fn a_fix_that_is_offered_works() {
        for (version, id, before, after) in [
            ("1.151.1", "editors-vscode-updates", "", Some("{\n    \"extensions.autoUpdateDelay\": 168\n}\n")),
            (
                "1.125.0",
                "editors-vscode-updates",
                "{\n  \"extensions.autoUpdateDelay\": 2 // mine\n}",
                Some("{\n  \"extensions.autoUpdateDelay\": 168 // mine\n}"),
            ),
            ("1.124.0", "editors-vscode-updates", "", None),
            // A longer wait is not made shorter.
            ("1.151.1", "editors-vscode-updates", "{\"extensions.autoUpdateDelay\": 500}", None),
            ("1.151.1", "editors-vscode-tasks", "{\"task.allowAutomaticTasks\": \"on\"}", Some("{\"task.allowAutomaticTasks\": \"off\"}")),
            ("1.108.2", "editors-vscode-tasks", "{\n  \"a\": 1\n}\n", Some("{\n  \"a\": 1,\n  \"task.allowAutomaticTasks\": \"off\"\n}\n")),
            ("1.151.1", "editors-vscode-tasks", "", None),
            (
                "1.151.1",
                "editors-vscode-trust",
                "{\"security.workspace.trust.enabled\": false}",
                Some("{\"security.workspace.trust.enabled\": true}"),
            ),
            // Nothing is offered for a file that cannot be read for certain.
            ("1.151.1", "editors-vscode-tasks", "{\"task.allowAutomaticTasks\": \"on\"", None),
        ] {
            let package = format!(r#"{{"version": "{version}"}}"#);
            let home = format!("me/{SETTINGS}");
            let mut files = vec![(CODE, package.as_str())];
            if !before.is_empty() {
                files.push((&home, before));
            }
            let wanted: Vec<_> = after.map(|a| (SETTINGS.to_owned(), a.to_owned())).into_iter().collect();
            assert_eq!(fixed(&files, id), wanted, "{id} {version} {before}");
        }
    }

    #[test]
    fn a_fix_of_cursor_that_is_offered_works() {
        for (id, before, after) in [
            ("editors-cursor-tasks", "{}", Some("{\n    \"task.allowAutomaticTasks\": \"off\"\n}")),
            ("editors-cursor-tasks", "{\"task.allowAutomaticTasks\": \"off\"}", None),
            ("editors-cursor-trust", "{\n}\n", Some("{\n    \"security.workspace.trust.enabled\": true\n}\n")),
            ("editors-cursor-trust", "{\"security.workspace.trust.enabled\": false}", Some("{\"security.workspace.trust.enabled\": true}")),
        ] {
            let home = format!("me/{CURSOR_SETTINGS}");
            let wanted: Vec<_> = after.map(|a| (CURSOR_SETTINGS.to_owned(), a.to_owned())).into_iter().collect();
            assert_eq!(fixed(&[(CURSOR, r#"{"version": "3.32.25"}"#), (&home, before)], id), wanted, "{id} {before}");
        }
        // Without the folder of its settings, it is not certain where they are.
        for id in ["editors-cursor-tasks", "editors-cursor-trust"] {
            assert!(fixed(&[(CURSOR, r#"{"version": "3.32.25"}"#)], id).is_empty(), "{id}");
        }
    }

    #[test]
    fn never_repeats_what_could_be_a_password() {
        let home = format!("me/{SETTINGS}");
        let cursor = format!("me/{CURSOR_SETTINGS}");
        let settings = r#"{"token": "SECRET", "extensions.autoUpdateDelay": "SECRET", "task.allowAutomaticTasks": "on",
            "security.workspace.trust.enabled": false, "http.proxy": "http://SECRET:SECRET@p.test"}"#;
        let me = Person::with(&[
            (CODE, r#"{"version": "1.151.1"}"#),
            (&home, settings),
            (CURSOR, r#"{"version": "3.32.25"}"#),
            (&cursor, settings),
        ]);
        let found = look(&me.mac(), GROUP);
        assert_eq!(found.len(), GROUP.checks.len(), "each of them has read something");
        assert!(found.iter().any(|f| !f.changes.is_empty()));
        assert!(found.iter().filter(|f| !f.changes.is_empty()).all(|f| !f.caveat.is_empty()), "what a fix costs is told");
        let all = format!("{found:?}");
        assert!(!all.contains("SECRET"), "{all}");
    }
}

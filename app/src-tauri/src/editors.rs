//! Tells the service which extensions and plugins the editors have, so it can compare them with what is known. It runs
//! here and not in the service, so it reads nothing that the person could not read.
//!
//! One `import` for each ecosystem and editor, with the name of the editor as the project. It is sent anew when
//! something was installed or removed.

use crate::service;
use guardian_import::editors::{Editor, Places, Stamp, look, stamp};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{LazyLock, Mutex, atomic::AtomicBool},
    time::UNIX_EPOCH,
};
use tauri::{AppHandle, Manager};

/// An ecosystem and the name of an editor.
type Of = (String, String);
type Pins = Vec<(String, String)>;

/// Where it is noted what the service was told of, so that what is gone is told as gone after a restart too.
fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("editors.json"))
}

/// What to tell the service: for each ecosystem and editor all that is there, and nothing for those in `told` that have
/// nothing any more. An editor whose folder was not read keeps what the service knows.
fn changes(editors: &[Editor], told: &BTreeSet<Of>) -> BTreeMap<Of, Pins> {
    let mut all = BTreeMap::<Of, Pins>::new();
    for editor in editors {
        for extension in &editor.extensions {
            for ecosystem in &extension.ecosystems {
                let pins = all.entry(((*ecosystem).to_owned(), editor.name.clone())).or_default();
                pins.push((extension.id.clone(), extension.version.clone()));
            }
        }
    }
    for of in told {
        all.entry(of.clone()).or_default();
    }
    let unread = |(ecosystem, name): &Of| editors.iter().any(|e| !e.read && e.name == *name && e.ecosystems.contains(&ecosystem.as_str()));
    all.retain(|of, _| !unread(of));
    all
}

/// Looks through the editors and tells the service, if something changed since the last time or `now` is set.
pub fn check(app: &AppHandle, now: bool) {
    // Also keeps two looks from running at once.
    static SEEN: LazyLock<Mutex<Option<Stamp>>> = LazyLock::new(Mutex::default);
    let (Ok(home), Ok(file)) = (app.path().home_dir(), file(app)) else { return };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let places = Places::of(&home);
    // Taken first, so that what changes while it is read is seen the next time.
    let current = stamp(&places);
    if !now && seen.as_ref() == Some(&current) {
        return;
    }
    let mut told: BTreeSet<Of> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    match tell(&look(&places, &AtomicBool::new(false)), &mut told) {
        Ok(()) => *seen = Some(current),
        // Asked again the next time.
        Err(e) => guardian_log::warn!("the service was not told about the extensions of your editors: {e}"),
    }
    let save = || -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
        std::fs::write(&file, serde_json::to_vec(&told)?)
    };
    if let Err(e) = save() {
        guardian_log::warn!("what the service was told about your editors was not noted: {e}");
    }
}

fn tell(editors: &[Editor], told: &mut BTreeSet<Of>) -> Result<(), String> {
    let changes = changes(editors, told);
    let at = UNIX_EPOCH.elapsed().map_err(|e| e.to_string())?.as_secs();
    let ask = |command| tauri::async_runtime::block_on(service::ask(command)).map(drop);
    for (of, pins) in &changes {
        let (ecosystem, project) = of;
        // Noted first: if the answer gets lost, it is still told as gone once it is.
        if !pins.is_empty() {
            told.insert(of.clone());
        }
        ask(json!({ "command": "import", "ecosystem": ecosystem, "project": project, "at": at, "pins": pins }))?;
        if pins.is_empty() {
            told.remove(of);
        }
    }
    if !changes.is_empty() {
        ask(json!({ "command": "imported" }))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_import::editors::{Extension, Origin};

    fn editor(name: &str, read: bool, extensions: &[(&str, &'static [&'static str])]) -> Editor {
        let extension = |&(id, ecosystems): &(&str, &'static [&'static str])| Extension {
            id: id.into(),
            version: "1".into(),
            ecosystems: ecosystems.to_vec(),
            origin: Origin::Unknown,
            installed: None,
            path: PathBuf::new(),
        };
        Editor {
            name: name.into(),
            folder: PathBuf::new(),
            ecosystems: vec!["vscode", "openvsx"],
            extensions: extensions.iter().map(extension).collect(),
            skipped: vec![],
            read,
        }
    }

    #[test]
    fn what_is_gone_is_told_as_gone_and_what_was_not_read_is_left_alone() {
        let of = |ecosystem: &str, name: &str| (ecosystem.to_owned(), name.to_owned());
        let told = BTreeSet::from([of("openvsx", "Code"), of("vscode", "Removed"), of("openvsx", "Cursor")]);
        let editors = [editor("Code", true, &[("a.b", &["vscode"]), ("c.d", &["vscode", "openvsx"])]), editor("Cursor", false, &[])];
        let all = changes(&editors, &told);
        let all: Vec<_> = all.iter().map(|((e, n), pins)| (e.as_str(), n.as_str(), pins.len())).collect();
        assert_eq!(all, [("openvsx", "Code", 1), ("vscode", "Code", 2), ("vscode", "Removed", 0)]);
        // An editor without extensions that was never told about is not worth telling.
        assert!(changes(&[editor("Empty", true, &[])], &BTreeSet::new()).is_empty());
    }
}

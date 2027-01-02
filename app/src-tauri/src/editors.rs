//! Tells the service which extensions and plugins the editors have, so it can compare them with what is known. It runs
//! here and not in the service, so it reads nothing that the person could not read.
//!
//! One `import` for each ecosystem and editor, with the name of the editor as the project. It is sent anew when
//! something was installed or removed.

use crate::service;
use guardian_import::editors::{Editor, Origin, Places, Stamp, look, stamp};
use serde_json::{Value, json};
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

/// Where an extension or plugin is installed, for the panel about it. Read now, so that what was removed is gone.
#[tauri::command]
pub async fn installed_extensions(app: AppHandle, ecosystem: String, package: String, version: String) -> Result<Vec<Value>, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let editors =
        tauri::async_runtime::spawn_blocking(move || look(&Places::of(&home), &AtomicBool::new(false))).await.map_err(|e| e.to_string())?;
    Ok(copies(&editors, &ecosystem, &package, &version))
}

fn copies(editors: &[Editor], ecosystem: &str, package: &str, version: &str) -> Vec<Value> {
    let Some(eco) = guardian_registry::by_id(ecosystem) else { return Vec::new() };
    let package = eco.normalize(package);
    let mut all = Vec::new();
    for editor in editors {
        for x in editor
            .extensions
            .iter()
            .filter(|x| x.ecosystems.contains(&eco.id()) && eco.normalize(&x.id) == package && (version.is_empty() || x.version == version))
        {
            // A plugin that is one jar lies among the others.
            let folder = if x.path.is_dir() { x.path.as_path() } else { x.path.parent().unwrap_or(&x.path) };
            all.push(json!({ "editor": editor.name, "version": x.version, "installed": x.installed, "from_file": x.origin == Origin::File, "folder": folder }));
        }
    }
    all
}

/// All that these alerts say under a name, each thing once. A list counts by what is in it.
fn texts<'a>(alerts: &[&'a Value], key: &str) -> Vec<&'a str> {
    let mut all: Vec<&str> = alerts
        .iter()
        .flat_map(|a| a[key].as_array().map_or_else(|| vec![&a[key]], |list| list.iter().collect()))
        .filter_map(Value::as_str)
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The notifications about malicious extensions and plugins: one for each name and version, whatever the number of lists
/// and editors. What each is about, its title and its text.
pub fn notices(alerts: &[Value]) -> Vec<(Value, String, String)> {
    let mut all = BTreeMap::<(&str, &str), Vec<&Value>>::new();
    for a in alerts.iter().filter(|a| a["malware"] == true) {
        all.entry((a["package"].as_str().unwrap_or_default(), a["version"].as_str().unwrap_or_default())).or_default().push(a);
    }
    all.into_iter()
        .map(|((package, version), alerts)| {
            let (noun, editors) = (texts(&alerts, "noun").first().copied().unwrap_or("extension"), texts(&alerts, "editors"));
            let place = if editors.is_empty() { String::new() } else { format!(" in {}", editors.join(", ")) };
            let what = if editors.is_empty() {
                "It was installed before this was known."
            } else {
                texts(&alerts, "remove").first().copied().unwrap_or_default()
            };
            let body = format!(
                "{} {what} Some malware reacts to a revoked token, so make sure it is gone before you revoke.",
                texts(&alerts, "why").join(" ")
            );
            (alerts[0].clone(), format!("Malicious {noun}{place}: {package} {version}"), body)
        })
        .collect()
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
    fn a_malicious_extension_is_told_about_once() {
        let alert = |ecosystem: &str, why: &str, editors: &[&str]| json!({ "ecosystem": ecosystem, "package": "pub.bad", "version": "1", "malware": true, "noun": "extension", "remove": "Uninstall it.", "why": why, "editors": editors });
        let mut warning = alert("vscode", "Spam.", &["Cursor"]);
        warning["malware"] = false.into();
        let all = notices(&[
            alert("vscode", "Listed by one.", &["Cursor"]),
            alert("openvsx", "Listed by two.", &["Cursor", "VSCodium"]),
            warning,
        ]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].1, "Malicious extension in Cursor, VSCodium: pub.bad 1");
        assert!(all[0].2.starts_with("Listed by one. Listed by two. Uninstall it."), "{}", all[0].2);
        let gone = notices(&[alert("vscode", "Listed.", &[])]);
        assert_eq!(gone[0].1, "Malicious extension: pub.bad 1");
        assert!(gone[0].2.contains("installed before this was known"), "{}", gone[0].2);
    }

    #[test]
    fn finds_the_copies_of_an_extension() {
        let editors = [editor("Code", true, &[("Pub.A", &["vscode"]), ("pub.b", &["vscode"])])];
        let found = copies(&editors, "vscode", "pub.a", "1");
        assert_eq!((found.len(), &found[0]["editor"], &found[0]["from_file"]), (1, &json!("Code"), &json!(false)));
        assert!(copies(&editors, "openvsx", "pub.a", "1").is_empty() && copies(&editors, "vscode", "pub.a", "2").is_empty());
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

//! Finds what was on this Mac before Guardian Shield, and what its lockfiles name now. It runs here and not in the
//! service, so it reads nothing that the person could not read, and macOS can ask before it opens a private folder.

use crate::{APP, editors, service};
use guardian_import::{Download, Item, Progress, Read256, Repository, Stamped};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};

const EVERY: Duration = Duration::from_secs(6 * 3600);
/// New downloads are few and cheap to notice: a file is only read once.
const DOWNLOADS: Duration = Duration::from_secs(600);
static STOP: AtomicBool = AtomicBool::new(false);
static RUNNING: Mutex<bool> = Mutex::new(false);

/// What the person chose, and how the last look went.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Import {
    folders: Vec<PathBuf>,
    at: Option<u64>,
    projects: usize,
    packages: usize,
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("import.json"))
}

fn load(app: &AppHandle) -> Import {
    file(app).ok().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(app: &AppHandle, import: &Import) -> Result<(), String> {
    let file = file(app)?;
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
        std::fs::write(&file, serde_json::to_vec(import)?)
    };
    write().map_err(|e| e.to_string())
}

/// The folders with projects that the person named, or else the usual ones.
pub fn folders(app: &AppHandle) -> Vec<PathBuf> {
    let named = load(app).folders;
    if named.is_empty() { app.path().home_dir().map(|h| guardian_import::usual_folders(&h)).unwrap_or_default() } else { named }
}

#[tauri::command]
pub fn import_state(app: AppHandle) -> Value {
    let import = load(&app);
    let usual = app.path().home_dir().map(|h| guardian_import::usual_folders(&h)).unwrap_or_default();
    json!({ "folders": import.folders, "usual": usual, "at": import.at, "projects": import.projects, "packages": import.packages, "running": *RUNNING.lock().unwrap() })
}

/// Remembers the folders and looks through them now. From then on they are looked through several times a day.
#[tauri::command]
pub fn import_run(app: AppHandle, folders: Vec<PathBuf>) -> Result<(), String> {
    save(&app, &Import { folders, ..load(&app) })?;
    std::thread::spawn(move || run(&app));
    Ok(())
}

#[tauri::command]
pub fn import_stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// Tells the service what tools keep of the downloads that did not pass through it, so it can compare them with the
/// lists of their sources.
fn check_downloads(app: &AppHandle) {
    static KEPT: LazyLock<Mutex<(Read256, Sent)>> = LazyLock::new(Mutex::default);
    let Ok(home) = app.path().home_dir() else { return };
    let (read, sent) = &mut *KEPT.lock().unwrap();
    for (ecosystem, files) in guardian_import::downloads(&home, &AtomicBool::new(false), read) {
        if sent.get(ecosystem) == Some(&files) {
            continue;
        }
        let command = json!({ "command": "downloads", "ecosystem": ecosystem, "files": files });
        // Kept back until the service has it.
        match tauri::async_runtime::block_on(service::ask(command)) {
            Ok(_) => drop(sent.insert(ecosystem, files)),
            Err(e) => guardian_log::warn!("the downloads of {ecosystem} were not compared: {e}"),
        }
    }
}

/// What the service was told last.
type Sent = HashMap<&'static str, Vec<Download>>;

pub fn repeat(app: AppHandle) {
    let downloads = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            check_downloads(&downloads);
            editors::check(&downloads, false);
            std::thread::sleep(DOWNLOADS);
        }
    });
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if !load(&app).folders.is_empty() {
                run(&app);
            } else if let Err(e) =
                app.path().home_dir().map_err(|e| e.to_string()).and_then(|h| tell_repositories(guardian_import::settings(&h)))
            {
                guardian_log::warn!("the repositories in your settings are not known: {e}");
            }
            std::thread::sleep(EVERY);
        }
    });
}

fn run(app: &AppHandle) {
    if std::mem::replace(&mut *RUNNING.lock().unwrap(), true) {
        return;
    }
    STOP.store(false, Ordering::Relaxed);
    check_downloads(app);
    editors::check(app, true);
    let result = look(app);
    *RUNNING.lock().unwrap() = false;
    if let Err(e) = &result {
        guardian_log::warn!("the import failed: {e}");
    }
    let _ = app.emit("import", json!({ "done": true, "error": result.err() }));
}

fn look(app: &AppHandle) -> Result<(), String> {
    let mut import = load(app);
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let tell = |p: Progress| {
        if let Some(app) = APP.get() {
            let _ = app.emit("import", json!({ "folders": p.folders, "lockfiles": p.lockfiles, "packages": p.packages }));
        }
    };
    let guardian_import::Found { mut items, stamps, repositories } = guardian_import::projects(&import.folders, &STOP, &tell);
    items.extend(guardian_import::caches(&home, &STOP));
    // Half a list would make the service believe that the rest is gone.
    if STOP.load(Ordering::Relaxed) {
        return Ok(());
    }
    // An older service does not know this. The rest is still worth telling.
    if let Err(e) = tell_repositories(guardian_import::merge(repositories, guardian_import::settings(&home))) {
        guardian_log::warn!("the service was not told about repositories: {e}");
    }
    let groups = group(items);
    import.projects = groups.keys().filter(|(_, p)| !p.is_empty()).map(|(_, p)| p).collect::<std::collections::HashSet<_>>().len();
    import.packages = groups.values().map(|(_, pins)| pins.len()).sum();
    for ((ecosystem, project), (at, pins)) in groups {
        tauri::async_runtime::block_on(service::ask(
            json!({ "command": "import", "ecosystem": ecosystem, "project": project, "at": at, "pins": pins }),
        ))?;
    }
    // All of an ecosystem at once, so that no project counts as seen before another. An older service does not know this.
    let mut of = HashMap::<&str, Vec<&Stamped>>::new();
    stamps.iter().for_each(|s| of.entry(s.ecosystem).or_default().push(s));
    for (ecosystem, found) in of {
        if let Err(e) = tauri::async_runtime::block_on(service::ask(json!({ "command": "stamps", "ecosystem": ecosystem, "found": found })))
        {
            guardian_log::warn!("the service was not told what versions stand for: {e}");
        }
    }
    tauri::async_runtime::block_on(service::ask(json!({ "command": "imported" })))?;
    import.at = UNIX_EPOCH.elapsed().ok().map(|d| d.as_secs());
    guardian_log::info!(projects = import.projects, packages = import.packages, "looked for existing packages");
    save(app, &import)
}

fn tell_repositories(all: Vec<Repository>) -> Result<(), String> {
    let found: Vec<_> =
        all.iter().map(|r| json!({ "ecosystem": r.ecosystem, "address": r.address.to_string(), "places": r.places })).collect();
    tauri::async_runtime::block_on(service::ask(json!({ "command": "found-repositories", "found": found }))).map(drop)
}

type Groups = HashMap<(&'static str, String), (i64, Vec<(String, String)>)>;

/// One entry per project and ecosystem, as old as its newest lockfile.
fn group(items: Vec<Item>) -> Groups {
    let mut groups = Groups::new();
    for i in items {
        let (at, pins) = groups.entry((i.ecosystem, i.project)).or_default();
        *at = (*at).max(i.at);
        pins.push((i.package, i.version));
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockfiles_of_one_project_count_together() {
        let item = |project: &str, package: &str, at| Item {
            ecosystem: "npm",
            project: project.into(),
            package: package.into(),
            version: "1.0.0".into(),
            at,
        };
        let groups = group(vec![item("/a", "x", 5), item("/a", "y", 9), item("/b", "x", 1)]);
        assert_eq!((groups.len(), groups[&("npm", "/a".to_owned())].0, groups[&("npm", "/a".to_owned())].1.len()), (2, 9, 2));
    }
}

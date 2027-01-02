//! VS Code and the editors built on it: Cursor, Windsurf, VSCodium and others.
//!
//! An app of this kind says in its `product.json` which folder below home it keeps its extensions in, and which gallery
//! it installs from. Each extension is a folder with a `package.json`, and `extensions.json` notes where each came from.

use super::{Editor, Extension, Folder, LINK, MOST, Origin, Places, Skipped, changed, named, readable};
use crate::{entries, read};
use guardian_registry::{ALL, Ecosystem};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

const MAX_PRODUCT: u64 = 4 << 20;
const MAX_PACKAGE: u64 = 8 << 20;
const MAX_NOTES: u64 = 16 << 20;
/// Profiles whose notes are read.
const MAX_PROFILES: usize = 100;

const MARKETPLACE: &str = "marketplace.visualstudio.com";
const OPEN_VSX: &str = "open-vsx.org";

/// The usual folders, for an editor whose app is not where apps usually are: folder, app, data folder and gallery.
const USUAL: &[(&str, &str, &str, &str)] = &[
    (".vscode", "Visual Studio Code", "Code", MARKETPLACE),
    (".vscode-insiders", "Visual Studio Code - Insiders", "Code - Insiders", MARKETPLACE),
    (".vscode-oss", "VSCodium", "VSCodium", OPEN_VSX),
    (".cursor", "Cursor", "Cursor", "marketplace.cursorapi.com"),
    (".windsurf", "Windsurf", "Windsurf", OPEN_VSX),
];

struct VsCode {
    name: String,
    extensions: PathBuf,
    /// Where the editor keeps the profiles of the person.
    data: PathBuf,
    /// The host of the gallery that the editor installs from. Empty if it names none.
    gallery: String,
}

pub(super) fn folders(places: &Places) -> Vec<Box<dyn Folder>> {
    let mut found: Vec<VsCode> = Vec::new();
    let mut add = |name: String, folder: &str, data: &str, gallery: String| {
        let extensions = places.home.join(folder).join("extensions");
        if found.iter().all(|e| e.extensions != extensions) && readable(&extensions) != Ok(false) {
            let data = places.home.join("Library/Application Support").join(data);
            found.push(VsCode { name, extensions, data, gallery });
        }
    };
    for applications in &places.applications {
        let mut apps: Vec<String> = entries(applications).into_iter().filter_map(|(name, _)| name.into_string().ok()).collect();
        apps.sort();
        for app in apps {
            let Some(name) = app.strip_suffix(".app") else { continue };
            let Some(product) = product(&applications.join(&app)) else { continue };
            let Some(folder) = product.data_folder_name.filter(|f| f.starts_with('.') && single(f)) else { continue };
            let data = product.name_short.filter(|n| single(n)).unwrap_or_else(|| name.to_owned());
            let gallery = product.extensions_gallery.and_then(|g| g.service_url).and_then(|u| host(&u)).unwrap_or_default();
            add(name.to_owned(), &folder, &data, gallery);
        }
    }
    for &(folder, name, data, gallery) in USUAL {
        add(name.to_owned(), folder, data, gallery.to_owned());
    }
    found.into_iter().map(|e| Box::new(e) as Box<dyn Folder>).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    data_folder_name: Option<String>,
    name_short: Option<String>,
    extensions_gallery: Option<Gallery>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gallery {
    service_url: Option<String>,
}

fn product(app: &Path) -> Option<Product> {
    let (body, _) = read(&app.join("Contents/Resources/app/product.json"), MAX_PRODUCT)?;
    serde_json::from_slice(&body).ok()
}

/// Whether a name is one folder, and not a way to somewhere else.
fn single(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && name.len() <= 100 && !name.contains(['/', '\0'])
}

fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    Some(rest.split(['/', ':', '?']).next()?.to_ascii_lowercase())
}

/// The ecosystems that share these editors.
fn shared() -> impl Iterator<Item = &'static dyn Ecosystem> {
    ALL.iter().copied().filter(|e| !e.galleries().is_empty())
}

/// What a copy from the gallery of `host` can be. All, for a gallery that is not known.
fn of_gallery(host: &str) -> Vec<&'static str> {
    let known: Vec<_> = shared().filter(|e| e.galleries().contains(&host)).map(|e| e.id()).collect();
    if known.is_empty() { shared().map(|e| e.id()).collect() } else { known }
}

/// What the editor noted about one extension.
#[derive(Clone, Copy)]
struct Note {
    origin: Origin,
    installed: Option<i64>,
}

/// The notes of one `extensions.json`, by the name of the folder. One from the gallery does not outweigh one from a file.
fn notes(body: &[u8], all: &mut HashMap<String, Note>) {
    let Ok(list) = serde_json::from_slice::<Vec<Value>>(body) else { return };
    for entry in list {
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
        let path = || entry.get("location").and_then(|l| text(l, "path").or_else(|| text(l, "fsPath")));
        let Some(folder) = text(&entry, "relativeLocation").or_else(|| path()?.rsplit('/').next().map(str::to_owned)) else { continue };
        let metadata = entry.get("metadata");
        let uuid = entry.get("identifier").and_then(|i| i.get("uuid")).is_some();
        // The same rule as the editor itself has for what older versions of it noted.
        let origin = match metadata.and_then(|m| m.get("source")).and_then(Value::as_str) {
            Some("gallery") => Origin::Gallery,
            Some(_) => Origin::File,
            None if uuid => Origin::Gallery,
            None => Origin::File,
        };
        let installed = metadata.and_then(|m| m.get("installedTimestamp")).and_then(Value::as_i64).map(|ms| ms / 1000);
        let note = all.entry(folder.to_ascii_lowercase()).or_insert(Note { origin, installed });
        if origin == Origin::File {
            note.origin = origin;
        }
        note.installed = note.installed.or(installed);
    }
}

#[derive(Deserialize)]
struct Package {
    publisher: Option<String>,
    name: Option<String>,
    version: Option<String>,
}

/// The name and version that a `package.json` gives.
fn package(body: &[u8]) -> Option<(String, String)> {
    let p: Package = serde_json::from_slice(body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body)).ok()?;
    let id = format!("{}.{}", p.publisher?, p.name?);
    let version = p.version?;
    (named(&id) && shared().all(|e| e.is_version(&version))).then_some((id, version))
}

/// What reads the files of these editors, for the fuzzer.
pub(super) fn fuzz(body: &[u8]) {
    let _ = serde_json::from_slice::<Product>(body).map(|p| p.extensions_gallery.and_then(|g| g.service_url).map(|u| host(&u)));
    package(body);
    notes(body, &mut HashMap::new());
}

impl VsCode {
    /// The notes of the default profile, which lie with the extensions, and those of the other profiles.
    fn note_files(&self) -> Vec<PathBuf> {
        let profiles = self.data.join("User/profiles");
        let others = entries(&profiles).into_iter().filter(|(_, kind)| kind.is_dir()).take(MAX_PROFILES);
        let mut files = vec![self.extensions.join("extensions.json")];
        files.extend(others.map(|(name, _)| profiles.join(name).join("extensions.json")));
        files
    }

    /// The folders that the editor no longer loads and removes later.
    fn obsolete(&self) -> HashSet<String> {
        let body = read(&self.extensions.join(".obsolete"), MAX_NOTES).map(|(body, _)| body).unwrap_or_default();
        let all: HashMap<String, bool> = serde_json::from_slice(&body).unwrap_or_default();
        all.into_iter().filter(|(_, gone)| *gone).map(|(folder, _)| folder.to_ascii_lowercase()).collect()
    }
}

impl Folder for VsCode {
    fn watched(&self) -> Vec<PathBuf> {
        let mut all = vec![self.extensions.clone(), self.extensions.join(".obsolete")];
        all.extend(self.note_files());
        all
    }

    fn read(&self, stop: &AtomicBool) -> Editor {
        let mut editor = Editor {
            name: self.name.clone(),
            folder: self.extensions.clone(),
            ecosystems: shared().map(|e| e.id()).collect(),
            extensions: Vec::new(),
            skipped: Vec::new(),
            read: true,
        };
        if let Err(why) = readable(&self.extensions) {
            editor.skipped.push(Skipped { path: self.extensions.clone(), why });
            editor.read = false;
            return editor;
        }
        let (mut noted, obsolete) = (HashMap::new(), self.obsolete());
        for (body, _) in self.note_files().iter().filter_map(|f| read(f, MAX_NOTES)) {
            notes(&body, &mut noted);
        }
        let from_gallery = of_gallery(&self.gallery);
        for (count, (name, kind)) in entries(&self.extensions).into_iter().enumerate() {
            let path = self.extensions.join(&name);
            let Some(name) = name.to_str().map(str::to_ascii_lowercase) else { continue };
            // The editor leaves these out too: what it keeps for itself, and what it is about to delete.
            if name.starts_with('.') || name.ends_with(".vsctmp") || obsolete.contains(&name) {
                continue;
            }
            if stop.load(Relaxed) || count >= MOST {
                editor.skipped.push(Skipped { path: self.extensions.clone(), why: "not all of it was looked at" });
                editor.read = false;
                break;
            }
            if !kind.is_dir() {
                if kind.is_symlink() {
                    editor.skipped.push(Skipped { path, why: LINK });
                }
                continue;
            }
            let Some((id, version)) = read(&path.join("package.json"), MAX_PACKAGE).and_then(|(body, _)| package(&body)) else {
                editor.skipped.push(Skipped { path, why: "no package.json that names it" });
                continue;
            };
            let note = noted.get(&name);
            // A folder that the editor knows nothing about was put there by someone.
            let origin = match note {
                Some(note) => note.origin,
                None if noted.is_empty() => Origin::Unknown,
                None => Origin::File,
            };
            editor.extensions.push(Extension {
                id,
                version,
                ecosystems: if origin == Origin::Gallery { from_gallery.clone() } else { editor.ecosystems.clone() },
                origin,
                installed: note.and_then(|n| n.installed).or_else(|| changed(&path)),
                path,
            });
        }
        editor
    }
}

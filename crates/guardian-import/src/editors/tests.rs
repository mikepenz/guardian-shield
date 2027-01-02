use super::*;
use std::{fs::File, io::Write, os::unix::fs::symlink};

/// A home folder and a folder of apps that are only for the test.
struct Mac {
    _dir: tempfile::TempDir,
    places: Places,
}

impl Mac {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let places = Places { home: dir.path().join("home"), applications: vec![dir.path().join("Applications")] };
        Self { _dir: dir, places }
    }

    fn write(&self, path: &str, body: &str) -> PathBuf {
        let path = self.places.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
        path
    }

    fn app(&self, name: &str, product: &str) {
        let path = self.places.applications[0].join(name).join("Contents/Resources/app/product.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, product).unwrap();
    }

    /// An extension in the editor that keeps them in `editor`.
    fn extension(&self, editor: &str, folder: &str, publisher: &str, name: &str, version: &str) {
        let body = format!(r#"{{"publisher":"{publisher}","name":"{name}","version":"{version}","contributes":{{}}}}"#);
        self.write(&format!("{editor}/extensions/{folder}/package.json"), &body);
    }

    /// A jar with these entries.
    fn jar(&self, path: &str, entries: &[(&str, &str)]) {
        let path = self.places.home.join("Library/Application Support").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, body) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn look(&self) -> Vec<Editor> {
        look(&self.places, &AtomicBool::new(false))
    }
}

fn found(editor: &Editor) -> Vec<(&str, &str, Origin, String)> {
    editor.extensions.iter().map(|e| (e.id.as_str(), e.version.as_str(), e.origin, e.ecosystems.join(" "))).collect()
}

fn why(editor: &Editor) -> Vec<(String, &str)> {
    editor.skipped.iter().map(|s| (s.path.file_name().unwrap().to_string_lossy().into_owned(), s.why)).collect()
}

const NOTE: &str = r#"{"identifier":{"id":"pub.NAME"},"version":"1.0.0","relativeLocation":"FOLDER","metadata":{"source":"SOURCE","installedTimestamp":1700000000000}}"#;

fn note(name: &str, folder: &str, source: &str) -> String {
    NOTE.replace("NAME", name).replace("FOLDER", folder).replace("SOURCE", source)
}

#[test]
fn knows_where_an_extension_of_vs_code_came_from() {
    let mac = Mac::new();
    mac.app(
        "Visual Studio Code.app",
        r#"{"dataFolderName":".vscode","nameShort":"Code","extensionsGallery":{"serviceUrl":"https://marketplace.visualstudio.com/_apis/public/gallery"}}"#,
    );
    mac.extension(".vscode", "pub.gallery-1.0.0", "Pub", "Gallery", "1.0.0");
    mac.extension(".vscode", "pub.file-1.0.0", "pub", "file", "1.0.0");
    mac.extension(".vscode", "pub.copied-1.0.0", "pub", "copied", "1.0.0");
    mac.extension(".vscode", "pub.profile-1.0.0", "pub", "profile", "1.0.0");
    mac.extension(".vscode", "pub.old-1.0.0-darwin-arm64", "pub", "old", "1.0.0");
    mac.extension(".vscode", "pub.deleted-1.0.0.vsctmp", "pub", "deleted", "1.0.0");
    mac.extension(".vscode", ".hidden", "pub", "hidden", "1.0.0");
    mac.write(".vscode/extensions/.obsolete", r#"{"pub.old-1.0.0-darwin-arm64":true}"#);
    let notes = [note("gallery", "pub.gallery-1.0.0", "gallery"), note("file", "pub.file-1.0.0", "vsix")].join(",");
    mac.write(".vscode/extensions/extensions.json", &format!("[{notes}]"));
    let profile = note("profile", "pub.profile-1.0.0", "gallery");
    mac.write("Library/Application Support/Code/User/profiles/abc/extensions.json", &format!("[{profile}]"));

    let editors = mac.look();
    assert_eq!(editors.len(), 1);
    let code = &editors[0];
    assert_eq!((code.name.as_str(), code.read, code.skipped.len()), ("Visual Studio Code", true, 0));
    assert_eq!(code.ecosystems, ["vscode", "openvsx"]);
    let both = || "vscode openvsx".to_owned();
    assert_eq!(
        found(code),
        [
            ("Pub.Gallery", "1.0.0", Origin::Gallery, "vscode".to_owned()),
            ("pub.copied", "1.0.0", Origin::File, both()),
            ("pub.file", "1.0.0", Origin::File, both()),
            ("pub.profile", "1.0.0", Origin::Gallery, "vscode".to_owned()),
        ]
    );
    assert_eq!(code.extensions[0].installed, Some(1_700_000_000));
    assert!(code.extensions[1].installed.is_some(), "the time of the folder stands in");
}

#[test]
fn an_editor_says_which_gallery_it_uses() {
    let mac = Mac::new();
    let product = |folder: &str, url: &str| format!(r#"{{"dataFolderName":"{folder}","extensionsGallery":{{"serviceUrl":"{url}"}}}}"#);
    mac.app("Cursor.app", &product(".cursor", "https://marketplace.cursorapi.com/_apis/public/gallery"));
    mac.app("Own.app", &product(".own", "https://gallery.example/x"));
    mac.app("Notes.app", "{}");
    mac.app("Odd.app", &product("../..", "https://open-vsx.org/vscode/gallery"));
    for editor in [".cursor", ".own", ".vscode-oss"] {
        mac.extension(editor, "pub.a-1.0.0", "pub", "a", "1.0.0");
        mac.write(&format!("{editor}/extensions/extensions.json"), &format!("[{}]", note("a", "pub.a-1.0.0", "gallery")));
    }
    let all: Vec<_> = mac.look().into_iter().map(|e| (e.name, e.extensions[0].ecosystems.join(" "))).collect();
    let expected = [("Cursor", "openvsx"), ("Own", "vscode openvsx"), ("VSCodium", "openvsx")];
    assert_eq!(all, expected.map(|(name, ecosystems)| (name.to_owned(), ecosystems.to_owned())));
}

#[test]
fn says_what_it_did_not_read() {
    let mac = Mac::new();
    mac.extension("elsewhere", "pub.real-1.0.0", "pub", "real", "1.0.0");
    mac.extension(".vscode", "pub.a-1.0.0", "pub", "a", "1.0.0");
    let extensions = mac.places.home.join(".vscode/extensions");
    symlink(mac.places.home.join("elsewhere/extensions/pub.real-1.0.0"), extensions.join("pub.linked-1.0.0")).unwrap();
    mac.write(".vscode/extensions/pub.broken-1.0.0/package.json", "{");
    mac.write(".vscode/extensions/pub.nameless-1.0.0/package.json", r#"{"version":"1.0.0"}"#);
    mac.write(".vscode/extensions/pub.odd-1.0.0/package.json", r#"{"publisher":"p\n","name":"x","version":"1"}"#);
    let huge = mac.write(".vscode/extensions/pub.huge-1.0.0/package.json", r#"{"publisher":"pub","name":"huge","version":"1"}"#);
    File::options().write(true).open(huge).unwrap().set_len(64 << 20).unwrap();
    fs::create_dir_all(mac.places.home.join(".vscode/extensions/pub.empty-1.0.0")).unwrap();
    // A package.json that is a link is not read either.
    fs::create_dir_all(mac.places.home.join(".vscode/extensions/pub.sneaky-1.0.0")).unwrap();
    symlink(mac.places.home.join("elsewhere/extensions/pub.real-1.0.0/package.json"), extensions.join("pub.sneaky-1.0.0/package.json"))
        .unwrap();
    // The folder of another editor is a link as a whole.
    fs::create_dir_all(mac.places.home.join(".cursor")).unwrap();
    symlink(mac.places.home.join("elsewhere/extensions"), mac.places.home.join(".cursor/extensions")).unwrap();

    let editors = mac.look();
    let (code, cursor) = (&editors[0], &editors[1]);
    assert_eq!(found(code), [("pub.a", "1.0.0", Origin::Unknown, "vscode openvsx".to_owned())]);
    let named = "no package.json that names it";
    let expected = ["broken", "empty", "huge", "linked", "nameless", "odd", "sneaky"]
        .map(|name| (format!("pub.{name}-1.0.0"), if name == "linked" { LINK } else { named }));
    assert_eq!(why(code), expected);
    assert!(code.read, "the rest of the folder is known");
    assert_eq!((cursor.name.as_str(), cursor.read, cursor.extensions.len()), ("Cursor", false, 0));
    assert_eq!(why(cursor), [("extensions".to_owned(), LINK)]);
}

#[test]
fn reads_the_plugins_of_the_ides() {
    let mac = Mac::new();
    let xml = |id: &str, version: &str| format!("<idea-plugin><id>{id}</id><version>{version}</version></idea-plugin>");
    let plugins = "JetBrains/IntelliJIdea2026.3/plugins";
    mac.jar(&format!("{plugins}/single.jar"), &[("META-INF/plugin.xml", &xml("org.single", "1.0"))]);
    // The descriptor is in the jar that is named like the plugin, and a library has one of its own.
    mac.jar(&format!("{plugins}/Big Tool/lib/annotations.jar"), &[("META-INF/plugin.xml", &xml("org.library", "9"))]);
    mac.jar(&format!("{plugins}/Big Tool/lib/big-tool-2.0.jar"), &[("META-INF/plugin.xml", &xml("org.bigtool", "2.0"))]);
    mac.jar(&format!("{plugins}/No Descriptor/lib/a.jar"), &[("a.txt", "a")]);
    let huge = xml("org.bomb", "1") + &" ".repeat(5 << 20);
    mac.jar(&format!("{plugins}/bomb.jar"), &[("META-INF/plugin.xml", &huge)]);
    mac.write("Library/Application Support/JetBrains/IntelliJIdea2026.3/plugins/broken.jar", "not a zip");
    mac.write("Library/Application Support/JetBrains/IntelliJIdea2026.3/plugins/notes.txt", "");
    mac.jar("Google/AndroidStudio2025.1.1/plugins/other.jar", &[("META-INF/plugin.xml", &xml("org.studio", "3"))]);
    // Not an IDE.
    mac.jar("Google/Chrome2.0/plugins/other.jar", &[("META-INF/plugin.xml", &xml("org.chrome", "1"))]);
    let dir = mac.places.home.join("Library/Application Support").join(plugins);
    symlink(dir.join("single.jar"), dir.join("linked.jar")).unwrap();

    let editors = mac.look();
    let names: Vec<_> = editors.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["IntelliJIdea2026.3", "AndroidStudio2025.1.1"]);
    let jetbrains = || "jetbrains".to_owned();
    assert_eq!(
        found(&editors[0]),
        [("org.bigtool", "2.0", Origin::Unknown, jetbrains()), ("org.single", "1.0", Origin::Unknown, jetbrains())]
    );
    assert_eq!(found(&editors[1]), [("org.studio", "3", Origin::Unknown, jetbrains())]);
    let none = "no plugin.xml that names it and its version";
    let expected = [("No Descriptor", none), ("bomb.jar", none), ("broken.jar", none), ("linked.jar", LINK)];
    assert_eq!(why(&editors[0]), expected.map(|(name, why)| (name.to_owned(), why)));
}

#[test]
fn notices_what_was_installed_or_removed() {
    let mac = Mac::new();
    assert_eq!((stamp(&mac.places), mac.look()), (Stamp::default(), vec![]));
    mac.extension(".vscode", "pub.a-1.0.0", "pub", "a", "1.0.0");
    let first = stamp(&mac.places);
    assert_ne!(first, Stamp::default());
    assert_eq!(stamp(&mac.places), first);
    mac.extension(".vscode", "pub.b-1.0.0", "pub", "b", "1.0.0");
    assert_ne!(stamp(&mac.places), first);
    // An editor without extensions is there, with nothing in it.
    fs::remove_dir_all(mac.places.home.join(".vscode/extensions/pub.a-1.0.0")).unwrap();
    fs::remove_dir_all(mac.places.home.join(".vscode/extensions/pub.b-1.0.0")).unwrap();
    let editors = mac.look();
    assert_eq!((editors.len(), editors[0].read, editors[0].extensions.len()), (1, true, 0));
}

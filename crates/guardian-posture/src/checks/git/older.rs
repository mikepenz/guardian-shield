//! Tools that still find bare repositories of their own by their folder, so they fail once Git refuses that: SwiftPM
//! before Xcode 27, Go before 1.24 and Carthage.

use crate::Mac;
use std::{fs, path::Path, path::PathBuf};

const COMMAND_LINE_TOOLS: &str = "/Library/Developer/CommandLineTools/usr/bin";
/// The first version of Xcode and of its command line tools whose SwiftPM names the repository.
const XCODE: u32 = 27;
/// The first version of Go that does.
const GO: (u32, u32) = (1, 24);

/// The apps of Xcode: those in the folders of apps, and the one that is chosen, wherever it is.
fn xcodes(mac: &Mac) -> Vec<PathBuf> {
    let folders = [Some(PathBuf::from("/Applications")), mac.home("Applications")];
    let named = |name: &str| name.starts_with("Xcode") && name.ends_with(".app");
    let mut found: Vec<PathBuf> = folders
        .into_iter()
        .flatten()
        .filter_map(|folder| fs::read_dir(mac.path(&folder)).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(named))
        .filter_map(|entry| fs::canonicalize(entry.path()).ok())
        .collect();
    let chosen = fs::canonicalize(mac.path(Path::new("/var/db/xcode_select_link"))).ok();
    let app = |p: &Path| p.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).map(Path::to_owned);
    found.extend(chosen.as_deref().and_then(app));
    found.sort();
    found.dedup();
    found
}

/// Whether there is the Git that comes with the tools of Apple. `/usr/bin/git` alone only asks to install them.
pub fn apple_git(mac: &Mac) -> bool {
    mac.path(Path::new(COMMAND_LINE_TOOLS)).join("git").exists() || !xcodes(mac).is_empty()
}

fn major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

fn xcode(app: &Path) -> Option<String> {
    let text = crate::read(&app.join("Contents/version.plist")).ok().flatten();
    let value = |text: &str| {
        let after = text.split_once("<key>CFBundleShortVersionString</key>")?.1.trim_start();
        major(after.strip_prefix("<string>")?.split_once("</string>")?.0)
    };
    match text.as_deref().and_then(value) {
        Some(version) => (version < XCODE).then(|| format!("Xcode {version}")),
        None => Some("an Xcode whose version could not be read".into()),
    }
}

/// The command line tools bring a SwiftPM of their own. macOS records their version with the installed package.
fn command_line_tools(mac: &Mac) -> Option<String> {
    if !mac.path(Path::new(COMMAND_LINE_TOOLS)).join("swift-package").exists() {
        return None;
    }
    let said = mac.ask("/usr/sbin/pkgutil", &["--pkg-info=com.apple.pkg.CLTools_Executables"]).ok().filter(|s| s.ok);
    match said.and_then(|s| major(s.text.lines().find_map(|l| l.strip_prefix("version: "))?)) {
        Some(version) => (version < XCODE).then(|| format!("Command Line Tools {version}")),
        None => Some("Command Line Tools whose version could not be read".into()),
    }
}

/// The Go in the path and the one where the installer of go.dev puts it. Its folder says which version it is.
fn go(mac: &Mac) -> impl Iterator<Item = String> {
    let installed = fs::canonicalize(mac.path(Path::new("/usr/local/go/bin/go"))).ok();
    [mac.program("go"), installed].into_iter().flatten().filter_map(|program| {
        let read = || {
            let text = crate::read(&program.ancestors().nth(2)?.join("VERSION")).ok()??;
            let mut parts = text.lines().next()?.strip_prefix("go")?.split('.');
            let number = |part: &str| part.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok();
            Some((number(parts.next()?)?, number(parts.next()?)?))
        };
        match read() {
            Some(version) => (version < GO).then(|| format!("Go {}.{}", version.0, version.1)),
            None => Some("a Go whose version could not be read".into()),
        }
    })
}

/// What is installed of them, as a person would call it.
pub fn found(mac: &Mac) -> Vec<String> {
    let mut all: Vec<String> = xcodes(mac).iter().filter_map(|app| xcode(app)).collect();
    all.extend(command_line_tools(mac));
    all.extend(go(mac));
    all.extend(mac.program("carthage").map(|_| "Carthage".to_owned()));
    all.dedup();
    all
}

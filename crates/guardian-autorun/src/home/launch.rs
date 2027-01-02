//! Launch items: what macOS starts when a person logs in, on a schedule or when files change.

use super::plist::{self, Value};
use crate::entry::{Command, Entry, Scope, Trigger};
use std::path::{Path, PathBuf};

/// Items in one folder that are looked at.
pub const MOST: usize = 500;

/// The lists in a folder of launch items.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let listed = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
    let lists = listed.map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("plist")));
    let mut all: Vec<PathBuf> = lists.take(MOST).collect();
    all.sort();
    all
}

/// When it starts, in words.
fn when(list: &Value) -> String {
    let set = |name: &str| list.get(name).is_some_and(|v| *v != Value::Switch(false));
    let every = list.get("StartInterval").and_then(Value::text).map(|s| format!("runs every {s} seconds"));
    let all = [
        set("RunAtLoad").then(|| "starts at login".to_owned()),
        set("KeepAlive").then(|| "is kept running".to_owned()),
        every,
        set("StartCalendarInterval").then(|| "runs on a schedule".to_owned()),
        (set("WatchPaths") || set("QueueDirectories")).then(|| "runs when files change".to_owned()),
    ];
    let all: Vec<String> = all.into_iter().flatten().collect();
    if all.is_empty() { "starts when it is asked for".to_owned() } else { all.join(", ") }
}

/// The entry of one item. `None` if the file is not a property list, an empty list if it runs nothing.
pub fn read(file: &Path, bytes: &[u8], home: &Path) -> Option<Vec<Entry>> {
    let list = plist::read(bytes)?;
    let text = |name: &str| list.get(name).and_then(Value::text);
    let arguments: Vec<&str> = list.get("ProgramArguments").map(Value::list).unwrap_or_default().iter().filter_map(Value::text).collect();
    let program = text("Program").or_else(|| arguments.first().copied()).or_else(|| text("BundleProgram"));
    let Some(program) = program else { return Some(Vec::new()) };
    let environment = match list.get("EnvironmentVariables") {
        Some(Value::Table(all)) => all.iter().filter_map(|(name, v)| Some(format!("{name}={}", v.text()?))).collect(),
        _ => Vec::new(),
    };
    let words = environment.into_iter().chain([program.to_owned()]).chain(arguments.iter().skip(1).map(|a| (*a).to_owned()));
    let label = text("Label").map(str::to_owned).unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    // Where it is said, if the file is written as text.
    let written = String::from_utf8_lossy(bytes);
    let line = written.lines().position(|l| l.contains("<key>ProgramArguments</key>") || l.contains("<key>Program</key>"));
    Some(vec![Entry {
        source: "login-item",
        trigger: Trigger::Login,
        file: file.to_owned(),
        line: line.map_or(1, |at| at + 1),
        title: format!("launch item “{label}”, {}", when(&list)),
        command: Command::Program(words.collect()),
        written: String::new(),
        folder: home.to_owned(),
        name: Some(label),
        scope: Scope::Home,
    }])
}

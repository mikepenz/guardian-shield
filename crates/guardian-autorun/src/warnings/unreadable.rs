//! A file that cannot be read here, while what reads it may be more forgiving.

use crate::{
    Warning,
    entry::{Command, Entry, Family, Scope, Trigger},
    files::{self, Refused},
};
use std::path::Path;

/// Words without which such a file does nothing by itself.
const WORDS: &[&str] = &["folderOpen", "hooks", "mcpServers", "mcp_servers", "initializeCommand", "create_worktree"];

fn told(source: &'static str, file: &Path, text: &str, reason: &str) -> (Entry, Warning) {
    let mut entry = Entry {
        source,
        trigger: Trigger::Agent,
        file: file.to_owned(),
        line: 1,
        title: "a file that could not be read".into(),
        command: Command::Value(String::new()),
        written: String::new(),
        folder: file.parent().unwrap_or(file).to_owned(),
        name: None,
        scope: Scope::Project,
    };
    if entry.family() == Some(Family::Editor) {
        entry.trigger = Trigger::Folder;
    }
    if source == "git" {
        entry.trigger = Trigger::Git;
    }
    entry.written = text.chars().take(64 << 10).collect();
    (entry, Warning { rule: "unreadable", reason: reason.into() })
}

fn names(text: &str) -> bool {
    WORDS.iter().any(|w| text.contains(w))
}

/// For a file that does not read as what it should be.
pub fn unparsed(source: &'static str, file: &Path, text: &str) -> Option<(Entry, Warning)> {
    let reason = "It cannot be read here but names hooks, tasks or servers. Editors forgive mistakes that this does not.";
    names(text).then(|| {
        let (mut entry, warning) = told(source, file, text, reason);
        // The rules for hidden text would only repeat what is wrong with it.
        entry.written.clear();
        entry.command = Command::Value(format!("{} bytes", text.len()));
        (entry, warning)
    })
}

/// For a file with more in it than is looked at.
pub fn too_many(source: &'static str, file: &Path) -> (Entry, Warning) {
    let (mut entry, warning) = told(source, file, "", "It has more entries than are looked at, which no usual project has.");
    entry.command = Command::Value("many entries".into());
    (entry, warning)
}

/// For a file that was not read at all.
pub fn refused(source: &'static str, file: &Path, refused: &Refused) -> Option<(Entry, Warning)> {
    let Refused::Large { bytes, all } = refused else { return None };
    let text = files::decode(bytes);
    let reason = "It is too large to be read as settings, which none of these are by themselves.";
    (!all || names(&text)).then(|| {
        let (mut entry, warning) = told(source, file, "", reason);
        entry.command = Command::Value(format!("more than {} MiB", files::SETTINGS >> 20));
        (entry, warning)
    })
}

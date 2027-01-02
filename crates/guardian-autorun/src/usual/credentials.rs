//! The helpers that keep the password of Git.

use crate::{entry::Command, shell, warnings::Seen};

pub fn look(seen: &Seen) -> Option<&'static str> {
    let key = seen.entry.name.as_deref()?;
    if !(key.starts_with("credential.") && key.ends_with(".helper")) {
        return None;
    }
    let Command::Shell(line) = &seen.entry.command else { return None };
    let pipelines = shell::parse(line);
    let [pipeline] = pipelines.as_slice() else { return None };
    let [simple] = pipeline.as_slice() else { return None };
    let words: Vec<&str> = simple.words.iter().map(String::as_str).collect();
    let gh = |program: &str| matches!(program, "gh" | "/opt/homebrew/bin/gh" | "/usr/local/bin/gh");
    match words[..] {
        ["osxkeychain"] => Some("the keychain of macOS"),
        ["manager" | "manager-core" | "/usr/local/share/gcm-core/git-credential-manager"] => Some("Git Credential Manager"),
        [program, "auth", "git-credential"] if gh(program) => Some("the GitHub CLI"),
        ["cache", ..] => Some("Git's memory cache"),
        _ => None,
    }
}

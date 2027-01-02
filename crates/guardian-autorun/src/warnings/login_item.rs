//! What starts at login or on a schedule and does not look like it: it calls itself Apple's, or runs a script that lies
//! where one does not see it.

use super::Seen;
use crate::{
    entry::Command,
    runs::Content,
    shell::{self, Call},
};
use std::path::Path;

/// Where macOS and Apple's tools keep their programs.
const APPLE: &[&str] =
    &["/System/", "/usr/bin/", "/usr/sbin/", "/usr/libexec/", "/bin/", "/sbin/", "/Library/Apple/", "/Library/Developer/"];
/// Hidden folders that version managers install into.
const INSTALLED: &[&str] = &[".nvm/versions/", ".volta/tools/", ".asdf/installs/", ".rbenv/versions/", ".pyenv/versions/", ".local/share/"];
const SCRIPTS: &[&str] = &["sh", "bash", "zsh", "command", "py", "rb", "pl", "js", "mjs", "cjs", "ts", "scpt", "applescript", "php"];

fn hidden(word: &str) -> bool {
    let below = word.split_once("/Library/Caches/").is_some();
    let installed = INSTALLED.iter().any(|folder| word.contains(folder));
    let mut parts = word.split('/').rev();
    // The file itself may well start with a dot.
    parts.next();
    below || (!installed && parts.any(|p| p.len() > 1 && p.starts_with('.') && p != ".."))
}

fn script(seen: &Seen, call: &Call, word: &str) -> bool {
    let named = Path::new(word).extension().is_some_and(|e| SCRIPTS.iter().any(|s| e.eq_ignore_ascii_case(s)));
    let read = seen.runs.iter().any(|r| r.named == word && matches!(&r.content, Content::File { bytes, .. } if bytes.starts_with(b"#!")));
    call.scripts.contains(&word) || named || read
}

/// A program of macOS that only runs what it is given says nothing about whose item it is.
fn apples(call: &Call) -> bool {
    call.reads.is_none() && APPLE.iter().any(|folder| call.program.starts_with(folder))
}

pub fn look(seen: &Seen) -> Option<&'static str> {
    let source = seen.entry.source;
    if !matches!(source, "login-item" | "cron") {
        return None;
    }
    let calls = || seen.commands.iter().flatten().filter_map(shell::call);
    let claims = seen.entry.name.as_deref().is_some_and(|label| label.to_ascii_lowercase().starts_with("com.apple."));
    if claims && !matches!(&seen.entry.command, Command::Program(_) if calls().all(|c| apples(&c))) {
        return Some("It calls itself Apple's but does not only run programs of macOS.");
    }
    let hides = calls().any(|call| {
        let words = std::iter::once(call.program).chain(call.scripts.iter().copied());
        words.into_iter().any(|word| hidden(word) && script(seen, &call, word))
    });
    hides.then_some("Runs a script from a hidden folder or a cache.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_hidden_folders_from_others() {
        for (word, wanted) in [
            ("/Users/a/.x/y.sh", true),
            ("~/.config/.y/z", true),
            ("/Users/a/Library/Caches/x/y.sh", true),
            ("/Users/a/x/.env", false),
            ("../x.sh", false),
            ("./x.sh", false),
            ("/Users/a/.nvm/versions/node/v1/bin/pm2", false),
            ("/opt/homebrew/bin/x", false),
        ] {
            assert_eq!(hidden(word), wanted, "{word}");
        }
    }
}

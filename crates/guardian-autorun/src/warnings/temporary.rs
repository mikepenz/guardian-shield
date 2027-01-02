//! What is run lies where anything may be dropped and nothing is kept.

use super::Seen;
use crate::shell;

const FOLDERS: &[&str] = &["/tmp/", "/private/tmp/", "/var/tmp/", "/private/var/tmp/", "/var/folders/", "$TMPDIR/", "${TMPDIR}/"];
/// Below the home folder.
const OF_HOME: &[&str] = &["Downloads/", "Library/Caches/", ".cache/"];

fn temporary(word: &str, home: &str) -> bool {
    let starts = |folder: &str, path: &str| path.get(..folder.len()).is_some_and(|start| start.eq_ignore_ascii_case(folder));
    let below = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|start| word.strip_prefix(start));
    let below = below.or_else(|| word.strip_prefix(home)?.strip_prefix('/'));
    FOLDERS.iter().any(|f| starts(f, word)) || below.is_some_and(|path| OF_HOME.iter().any(|f| starts(f, path)))
}

pub fn look(seen: &Seen) -> Option<&'static str> {
    let home = seen.home.to_string_lossy();
    let mut inside = false;
    // By the command as it is written: a project can itself lie in such a folder.
    seen.commands
        .iter()
        .flatten()
        .filter_map(shell::call)
        .any(|call| {
            let runs = std::iter::once(call.program).chain(call.scripts.iter().copied());
            let found = runs.into_iter().any(|w| temporary(w, &home) || (inside && w.starts_with("./")));
            if call.name == "cd" {
                inside = call.args.first().is_some_and(|to| temporary(&format!("{}/", to.trim_end_matches('/')), &home));
            }
            found
        })
        .then_some("Runs a file from a temporary, download or cache folder.")
}

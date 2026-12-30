//! Hands a task to Claude Code. A link takes too little, so the task is written to a file, and Claude Code is started
//! with one line that names it. The line is not sent: the person presses Return.
//!
//! By default a `claude-cli://` link does that, in the terminal that Claude Code picks ([`link`]). Terminals that such a
//! link does not know are each opened by a module of their own ([`rex`]).

mod link;
mod rex;

use std::{
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

/// Writes `task`, which is markdown, and starts Claude Code with it in the clone of `repository`, or in `folder`, as far
/// as given. `terminal` is one that [`claude_terminals`] named, or nothing for the choice of Claude Code.
#[tauri::command]
pub async fn send_to_claude(
    app: AppHandle,
    task: String,
    repository: Option<String>,
    folder: Option<String>,
    terminal: Option<String>,
) -> Result<(), String> {
    let file = write(&shelf(), &task).map_err(|_| "claude-unwritten".to_string())?;
    let line = format!("Read {} and help me with the task it describes.", file.display());
    let repository = repository.filter(|n| is_repository(n));
    let folder = folder.filter(|p| is_folder(p));
    match terminal.as_deref() {
        Some(rex::ID) => {
            let home = app.path().home_dir().map_err(|e| e.to_string())?;
            let folders = crate::import::folders(&app);
            let started =
                tauri::async_runtime::spawn_blocking(move || rex::open(&home, &folders, &line, repository.as_deref(), folder.as_deref()));
            started.await.map_err(|e| e.to_string())?
        }
        _ => link::open(&line, repository.as_deref(), folder.as_deref()).await,
    }
}

/// The terminals on this Mac that a person can pick besides the choice of Claude Code.
#[tauri::command]
pub fn claude_terminals(app: AppHandle) -> Vec<&'static str> {
    let home = app.path().home_dir().ok();
    home.filter(|home| rex::program(home).is_some()).map(|_| rex::ID).into_iter().collect()
}

/// `owner/name`, with nothing in it that a link or a shell would read.
fn is_repository(name: &str) -> bool {
    let part = |p: &str| !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    name.split_once('/').is_some_and(|(owner, repo)| part(owner) && part(repo))
}

/// A whole path, as it is written.
fn is_folder(path: &str) -> bool {
    path.starts_with('/') && !path.chars().any(hidden) && path.split('/').all(|part| part != "..")
}

/// Removes what was written before. A task says where something is weak, so it does not stay longer than it has to.
pub fn forget() {
    let _ = std::fs::remove_dir_all(shelf());
}

/// In the temporary folder of this user, which others cannot read.
fn shelf() -> PathBuf {
    std::env::temp_dir().join("guardian-shield-claude")
}

fn write(shelf: &Path, task: &str) -> std::io::Result<PathBuf> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(shelf)?;
    // What a person does not see in the file must not be in it either: parts of a task are written by other people.
    let task: String = task.chars().filter(|c| matches!(c, '\n' | '\t') || !hidden(*c)).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = shelf.join(format!("task-{now}.md"));
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?.write_all(task.as_bytes())?;
    Ok(path)
}

/// Control characters and the ones that reorder or hide text.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_long_task_goes_into_a_file_of_the_person_only() {
        let folder = std::env::temp_dir().join(format!("guardian-shield-test-{}", std::process::id()));
        let task = format!("# Task\n\ta\u{202e}b\u{1b}c\u{e0041}\n{}", "é".repeat(20_000));
        let file = write(&folder, &task).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("# Task\n\tabc\n{}", "é".repeat(20_000)));
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_a_whole_name_or_path_says_where_to_start() {
        assert!(is_repository("me/app.rs") && is_folder("/Users/me/my app"));
        assert!(!["me/app&q=x", "../app", "me", "me/a b", "me/a/b"].into_iter().any(is_repository));
        assert!(!["app", "/a/../b", "/a\nb"].into_iter().any(is_folder));
    }
}

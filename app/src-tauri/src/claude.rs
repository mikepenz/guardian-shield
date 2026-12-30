//! Hands a task to Claude Code. A link takes too little, so the task is written to a file, and the link opens Claude
//! Code with one line that names it. The line is not sent: the person presses Return.

use crate::bridge;
use std::{
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Writes `task`, which is markdown, and opens Claude Code in the clone of `repository`, or in `folder`, as far as given.
#[tauri::command]
pub async fn send_to_claude(task: String, repository: Option<String>, folder: Option<String>) -> Result<(), String> {
    let file = write(&shelf(), &task).map_err(|_| "claude-unwritten".to_string())?;
    let link = link(&file, repository.as_deref(), folder.as_deref());
    // macOS says no if nothing on this Mac opens such a link.
    bridge::call("open", &link).await.map(drop).map_err(|_| "claude-missing".into())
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

fn link(file: &Path, repository: Option<&str>, folder: Option<&str>) -> String {
    let line = format!("Read {} and help me with the task it describes.", file.display());
    let mut link = format!("claude-cli://open?q={}", encode(&line));
    let part = |p: &str| !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if let Some(name) = repository.filter(|n| n.split_once('/').is_some_and(|(owner, repo)| part(owner) && part(repo))) {
        link += &format!("&repo={name}");
    } else if let Some(path) = folder.filter(|p| p.starts_with('/') && !p.chars().any(hidden) && p.split('/').all(|part| part != "..")) {
        link += &format!("&cwd={}", encode(path));
    }
    link
}

/// Control characters and the ones that reorder or hide text.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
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
        assert!(link(&file, None, None).len() < 500);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_link_names_the_file_and_nothing_else() {
        let made = link(Path::new("/tmp/a b&cwd=x.md"), None, None);
        assert_eq!(made, "claude-cli://open?q=Read%20%2Ftmp%2Fa%20b%26cwd%3Dx.md%20and%20help%20me%20with%20the%20task%20it%20describes.");
    }

    #[test]
    fn only_a_whole_name_or_path_says_where_to_start() {
        let file = Path::new("/tmp/a.md");
        let plain = link(file, None, None);
        assert_eq!(link(file, Some("me/app.rs"), None), format!("{plain}&repo=me/app.rs"));
        assert_eq!(link(file, None, Some("/Users/me/my app")), format!("{plain}&cwd=%2FUsers%2Fme%2Fmy%20app"));
        for (repository, folder) in [(Some("me/app&q=x"), None), (Some("../app"), None), (None, Some("app")), (None, Some("/a/../b"))] {
            assert_eq!(link(file, repository, folder), plain);
        }
    }
}

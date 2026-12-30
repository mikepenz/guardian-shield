//! Opens Claude Code in a new tab of Rex. The link of Claude Code does not know Rex, so its command line is asked.
//!
//! `--prefill` is what the link handler of Claude Code uses itself to fill in a line without sending it. It is not in
//! `claude --help`: should it go, the tab shows that Claude Code does not know it.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const ID: &str = "rex";

/// Where Rex puts its command line, which is not in the `PATH` of an app.
pub fn program(home: &Path) -> Option<PathBuf> {
    let own = home.join("Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex");
    Some(own).filter(|p| p.is_file()).or_else(|| guardian_posture::program(home, "rex"))
}

pub fn open(home: &Path, folders: &[PathBuf], line: &str, repository: Option<&str>, folder: Option<&str>) -> Result<(), String> {
    let rex = program(home).ok_or("rex-failed")?;
    let claude = guardian_posture::program(home, "claude")
        .or_else(|| Some(home.join(".local/bin/claude")).filter(|p| p.is_file()))
        .ok_or("claude-not-installed")?;
    let at = folder.map(PathBuf::from).or_else(|| clone_of(folders, repository?)).unwrap_or_else(|| home.to_path_buf());
    // A new tab needs a session. Without one, a session is made.
    let tab = |command: &[&str]| {
        let mut rex = Command::new(&rex);
        // Set if the app was started from a terminal of Rex, and then the tab would follow that one.
        rex.env_remove("REX_BLOCK").env_remove("REX_SESSION");
        rex.args(command).arg("-c").arg(&at).arg("--").arg(&claude).args(["--prefill", line]);
        rex.output().is_ok_and(|out| out.status.success())
    };
    if !tab(&["run", "--label", "Claude"]) && !tab(&["new", "claude"]) {
        return Err("rex-failed".into());
    }
    let _ = Command::new("/usr/bin/open").args(["-b", "com.superlogical.rex"]).status();
    Ok(())
}

/// A clone of the repository below the folders with projects, the one nearest to them.
fn clone_of(folders: &[PathBuf], repository: &str) -> Option<PathBuf> {
    const DEPTH: usize = 3;
    let name = repository.split_once('/')?.1;
    let mut level: Vec<PathBuf> = folders.to_vec();
    for _ in 0..DEPTH {
        let mut below: Vec<PathBuf> = level
            .iter()
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.') && entry.file_name() != "node_modules")
            .map(|entry| entry.path())
            .collect();
        below.sort();
        let is_it = |path: &&PathBuf| {
            path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name))
                && std::fs::read_to_string(path.join(".git/config")).is_ok_and(|config| points_to(&config, repository))
        };
        if let Some(found) = below.iter().find(is_it) {
            return Some(found.clone());
        }
        level = below;
    }
    None
}

/// Whether a remote in these settings of Git is that repository on GitHub.
fn points_to(config: &str, repository: &str) -> bool {
    let repository = repository.to_ascii_lowercase();
    config.lines().filter_map(|line| line.trim().strip_prefix("url")?.trim_start().strip_prefix('=')).any(|url| {
        let url = url.trim().trim_end_matches('/').to_ascii_lowercase();
        let url = url.strip_suffix(".git").unwrap_or(&url);
        url.strip_suffix(&repository).is_some_and(|host| host.ends_with("github.com:") || host.ends_with("github.com/"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_is_known_by_where_it_comes_from() {
        for url in ["git@github.com:Me/App.git", "https://github.com/me/app", "ssh://git@github.com/me/app/"] {
            assert!(points_to(&format!("[remote \"origin\"]\n\turl = {url}\n"), "me/app"), "{url}");
        }
        for url in ["git@github.com:me/apps.git", "https://github.com/notme/app", "https://example.com/me/app"] {
            assert!(!points_to(&format!("\turl = {url}\n"), "me/app"), "{url}");
        }
    }

    #[test]
    fn the_clone_is_found_below_the_folders_with_projects() {
        let root = std::env::temp_dir().join(format!("guardian-shield-clone-{}", std::process::id()));
        for (folder, url) in [("other/app", "git@github.com:you/app.git"), ("group/deeper/app", "git@github.com:me/app.git")] {
            std::fs::create_dir_all(root.join(folder).join(".git")).unwrap();
            std::fs::write(root.join(folder).join(".git/config"), format!("\turl = {url}\n")).unwrap();
        }
        let folders = [root.clone()];
        assert_eq!(clone_of(&folders, "me/app"), Some(root.join("group/deeper/app")));
        assert_eq!(clone_of(&folders, "me/gone"), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}

//! Tells coding agents how to work with Guardian Shield, in the folder where each of them looks for skills.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const TEXT: &str = include_str!("../skill/SKILL.md");
const NAME: &str = "guardian-shield";

/// The agents, how to tell that one is there, and where it looks. There is no folder that all of them read.
const AGENTS: [(&str, &[&str], &str); 6] = [
    ("Claude Code", &[".claude"], ".claude/skills"),
    ("Codex and others", &[".agents", ".codex"], ".agents/skills"),
    ("Gemini CLI", &[".gemini"], ".gemini/skills"),
    ("Cursor", &[".cursor"], ".cursor/skills"),
    ("GitHub Copilot", &[".copilot"], ".copilot/skills"),
    ("OpenCode", &[".config/opencode"], ".config/opencode/skills"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Missing,
    /// From another version, or changed by someone.
    Old,
    Ready,
}

#[derive(Debug)]
pub struct Place {
    pub agent: &'static str,
    pub file: PathBuf,
    pub state: State,
}

/// Where the skill belongs on this Mac.
pub fn places(home: &Path) -> Vec<Place> {
    AGENTS
        .iter()
        .filter(|(_, signs, _)| signs.iter().any(|s| home.join(s).is_dir()))
        .map(|(agent, _, skills)| {
            let file = home.join(skills).join(NAME).join("SKILL.md");
            let state = match fs::read(&file) {
                Ok(text) if text == TEXT.as_bytes() => State::Ready,
                Ok(_) => State::Old,
                Err(_) => State::Missing,
            };
            Place { agent, file, state }
        })
        .collect()
}

/// Adds the skill, or brings it up to date. Returns the files that changed.
pub fn install(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for place in places(home).into_iter().filter(|p| p.state != State::Ready) {
        crate::write(&place.file, TEXT)?;
        changed.push(place.file);
    }
    Ok(changed)
}

/// Removes our file, and its folder if nothing else is in there.
pub fn remove(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for place in places(home).into_iter().filter(|p| p.state != State::Missing) {
        fs::remove_file(&place.file)?;
        let _ = place.file.parent().map(fs::remove_dir);
        removed.push(place.file);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_and_goes_only_where_agents_are() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        assert!(install(home).unwrap().is_empty(), "no agent, no folder");
        fs::create_dir_all(home.join(".claude/skills/other")).unwrap();
        fs::create_dir(home.join(".codex")).unwrap();
        let files = [home.join(".claude/skills/guardian-shield/SKILL.md"), home.join(".agents/skills/guardian-shield/SKILL.md")];
        assert_eq!(install(home).unwrap(), files);
        assert!(install(home).unwrap().is_empty() && places(home).iter().all(|p| p.state == State::Ready));
        fs::write(&files[0], "older").unwrap();
        assert_eq!(places(home)[0].state, State::Old);
        assert_eq!(install(home).unwrap(), files[..1]);
        fs::write(files[1].with_file_name("mine.md"), "x").unwrap();
        assert_eq!(remove(home).unwrap(), files);
        assert!(!files[0].parent().unwrap().exists() && home.join(".claude/skills/other").exists());
        assert!(files[1].with_file_name("mine.md").exists(), "what is not ours stays");
    }

    #[test]
    fn has_what_agents_need_to_find_it() {
        let head = TEXT.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")).unwrap().0;
        assert!(head.starts_with(&format!("name: {NAME}\n")));
        // Agents cut or refuse longer ones.
        assert!(head.split_once("description: ").unwrap().1.len() <= 1024);
    }
}

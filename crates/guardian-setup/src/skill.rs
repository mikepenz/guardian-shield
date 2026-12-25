//! Tells coding agents how to work with Guardian Shield, in the folder where each of them looks for skills.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const TEXT: &str = include_str!("../skill/SKILL.md");
const NAME: &str = "guardian-shield";

/// A coding agent: how to tell that it is installed, and where it looks for skills. There is no folder that all of them read.
struct Agent {
    name: &'static str,
    programs: &'static [&'static str],
    apps: &'static [&'static str],
    /// In the home folder.
    skills: &'static str,
}

const AGENTS: &[Agent] = &[
    Agent { name: "Claude Code", programs: &["claude"], apps: &[], skills: ".claude/skills" },
    Agent { name: "Codex", programs: &["codex"], apps: &["Codex"], skills: ".agents/skills" },
    Agent { name: "Antigravity", programs: &["agy"], apps: &["Antigravity"], skills: ".gemini/config/skills" },
    Agent { name: "Cursor", programs: &["cursor", "cursor-agent"], apps: &["Cursor"], skills: ".cursor/skills" },
    Agent { name: "GitHub Copilot", programs: &["copilot"], apps: &[], skills: ".copilot/skills" },
    Agent { name: "OpenCode", programs: &["opencode"], apps: &["OpenCode"], skills: ".config/opencode/skills" },
];

/// Apps are started without the PATH of a terminal, so the usual folders are looked at as well.
const PROGRAMS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
const OWN_PROGRAMS: [&str; 7] =
    [".local/bin", ".claude/local", ".bun/bin", ".npm-global/bin", ".volta/bin", ".opencode/bin", "Library/pnpm"];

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

/// Where to look on a Mac.
pub struct Skill {
    home: PathBuf,
    programs: Vec<PathBuf>,
    apps: Vec<PathBuf>,
}

impl Skill {
    pub fn new(home: &Path) -> Self {
        let mut programs: Vec<_> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        programs.extend(PROGRAMS.map(PathBuf::from));
        programs.extend(OWN_PROGRAMS.map(|p| home.join(p)));
        Self { home: home.to_owned(), programs, apps: vec!["/Applications".into(), home.join("Applications")] }
    }

    fn has(&self, agent: &Agent) -> bool {
        // A settings folder proves nothing: other tools make them, and they stay when an agent is gone.
        agent.programs.iter().any(|p| self.programs.iter().any(|dir| dir.join(p).is_file()))
            || agent.apps.iter().any(|a| self.apps.iter().any(|dir| dir.join(format!("{a}.app")).is_dir()))
    }

    /// The agents on this Mac, and those that are gone but still have the skill, so that it can be removed.
    pub fn places(&self) -> Vec<Place> {
        let place = |agent: &Agent| {
            let file = self.home.join(agent.skills).join(NAME).join("SKILL.md");
            let state = match fs::read(&file) {
                Ok(text) if text == TEXT.as_bytes() => State::Ready,
                Ok(_) => State::Old,
                Err(_) => State::Missing,
            };
            (state != State::Missing || self.has(agent)).then_some(Place { agent: agent.name, file, state })
        };
        AGENTS.iter().filter_map(place).collect()
    }

    /// Adds the skill, or brings it up to date. Returns the files that changed.
    pub fn install(&self) -> io::Result<Vec<PathBuf>> {
        let mut changed = Vec::new();
        for place in self.places().into_iter().filter(|p| p.state != State::Ready) {
            crate::write(&place.file, TEXT)?;
            changed.push(place.file);
        }
        Ok(changed)
    }

    /// Removes our file, and its folder if nothing else is in there.
    pub fn remove(&self) -> io::Result<Vec<PathBuf>> {
        let mut removed = Vec::new();
        for place in self.places().into_iter().filter(|p| p.state != State::Missing) {
            fs::remove_file(&place.file)?;
            let _ = place.file.parent().map(fs::remove_dir);
            removed.push(place.file);
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_and_goes_only_where_agents_are() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let skill = Skill { home: home.into(), programs: vec![home.join("bin")], apps: vec![home.join("Applications")] };
        // Left behind by something else.
        for folder in [".claude/skills/other", ".codex", ".agents/skills", ".gemini", ".cursor", "bin"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        assert!(skill.places().is_empty() && skill.install().unwrap().is_empty(), "no agent, no skill");
        fs::write(home.join("bin/claude"), "").unwrap();
        fs::create_dir_all(home.join("Applications/Antigravity.app")).unwrap();
        let files = [home.join(".claude/skills/guardian-shield/SKILL.md"), home.join(".gemini/config/skills/guardian-shield/SKILL.md")];
        assert_eq!(skill.install().unwrap(), files);
        assert!(skill.install().unwrap().is_empty() && skill.places().iter().all(|p| p.state == State::Ready));
        fs::write(&files[0], "older").unwrap();
        assert_eq!(skill.places()[0].state, State::Old);
        assert_eq!(skill.install().unwrap(), files[..1]);
        fs::write(files[1].with_file_name("mine.md"), "x").unwrap();
        fs::remove_dir(home.join("Applications/Antigravity.app")).unwrap();
        assert_eq!(skill.remove().unwrap(), files, "also where the agent is gone");
        assert!(!files[0].parent().unwrap().exists() && home.join(".claude/skills/other").exists());
        assert!(files[1].with_file_name("mine.md").exists(), "what is not ours stays");
        assert_eq!(skill.places().len(), 1);
    }

    #[test]
    fn has_what_agents_need_to_find_it() {
        let head = TEXT.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")).unwrap().0;
        assert!(head.starts_with(&format!("name: {NAME}\n")));
        // Agents cut or refuse longer ones.
        assert!(head.split_once("description: ").unwrap().1.len() <= 1024);
    }
}

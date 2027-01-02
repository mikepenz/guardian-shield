//! What a source reads: one thing that runs by itself.

use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// What makes it run.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    /// Opening the folder in an editor.
    Folder,
    /// Starting a coding agent, or what it does while it works.
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// A line that a shell reads.
    Shell(String),
    /// A program and its arguments, without a shell.
    Program(Vec<String>),
    /// An address that something is sent to.
    Address(String),
    /// A setting that decides what runs, without being a command itself.
    Value(String),
}

impl Command {
    /// As one text, which for a program is quoted so that it reads back.
    pub fn text(&self) -> String {
        match self {
            Self::Shell(text) | Self::Address(text) | Self::Value(text) => text.clone(),
            Self::Program(words) => words.iter().map(|w| crate::shell::quoted(w)).collect::<Vec<_>>().join(" "),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub source: &'static str,
    pub trigger: Trigger,
    pub file: PathBuf,
    /// From 1.
    pub line: usize,
    pub title: String,
    pub command: Command,
    /// The lines of the file that say it, as they are written there.
    pub written: String,
    /// Where the command runs, and what its relative paths start at.
    pub folder: PathBuf,
}

/// Whose settings a file belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Editor,
    Agent,
}

/// Folders and files by which the settings of editors and of agents are known.
const EDITOR: &[&str] = &[".vscode", ".idea", ".zed"];
const AGENT: &[&str] = &[".claude", ".codex", ".cursor", ".gemini"];

impl Family {
    /// Whose folder a path goes through.
    pub fn of(path: &Path) -> Option<Self> {
        path.components().find_map(|part| {
            let Component::Normal(part) = part else { return None };
            let part = part.to_str()?;
            let is = |all: &[&str]| all.iter().any(|f| part.eq_ignore_ascii_case(f));
            if is(EDITOR) { Some(Self::Editor) } else { is(AGENT).then_some(Self::Agent) }
        })
    }
}

impl Entry {
    /// Whether it is an editor or an agent that runs it.
    pub fn family(&self) -> Family {
        let workspace = self.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"));
        match Family::of(&self.file) {
            _ if workspace => Family::Editor,
            Some(family) => family,
            None => Family::Agent,
        }
    }
}

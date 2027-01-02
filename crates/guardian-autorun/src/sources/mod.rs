//! Every kind of file that can make something run, each in a module of its own. A source says which files it reads and
//! what in them runs. To add one, write its file and name it in `ALL`.

mod claude;
mod claude_json;
mod codex;
mod copilot;
mod cursor;
mod devcontainer;
mod frontmatter;
mod gemini;
pub mod git;
mod hooks;
mod jetbrains;
mod mcp;
mod vscode;
pub mod xml;
mod zed;

use crate::{
    entry::{Command, Entry, Scope, Trigger},
    files,
    json::Node,
};
use std::path::Path;

/// A file of a project.
pub struct File<'a> {
    pub path: &'a Path,
    /// The folder of the project, where its commands run.
    pub folder: &'a Path,
    /// How far the links of the project may lead, for files that belong to this one.
    pub within: &'a Path,
    /// Whether the file is of a project or of the person.
    pub scope: Scope,
    pub text: &'a str,
}

impl File<'_> {
    /// An entry that is written at `at`.
    fn entry(&self, source: &'static str, trigger: Trigger, at: Node, title: String, command: Command) -> Entry {
        let (line, written) = (at.line(), at.written());
        let (file, folder) = (self.path.to_owned(), self.folder.to_owned());
        Entry { source, trigger, file, line, title, command, written, folder, name: None, scope: self.scope }
    }

    fn named(&self, end: &str) -> bool {
        self.path.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().ends_with(end))
    }
}

pub trait Source: Sync {
    fn id(&self) -> &'static str;
    /// Below a folder of a project. A `*` stands for any part of a name.
    fn places(&self) -> &'static [&'static str];
    /// `None` if the file does not read as what it should be.
    fn read(&self, file: &File) -> Option<Vec<Entry>>;
    /// The largest file that is read.
    fn most(&self) -> u64 {
        files::SETTINGS
    }
}

pub const CLAUDE: &dyn Source = &claude::Claude;
pub const CLAUDE_JSON: &dyn Source = &claude_json::ClaudeJson;
pub const CODEX: &dyn Source = &codex::Codex;
pub const COPILOT: &dyn Source = &copilot::Copilot;
pub const CURSOR: &dyn Source = &cursor::Cursor;
pub const GEMINI: &dyn Source = &gemini::Gemini;
pub const MCP: &dyn Source = &mcp::Mcp;
pub const VSCODE: &dyn Source = &vscode::VsCode;
pub const ZED: &dyn Source = &zed::Zed;

/// What projects are looked through with.
pub const ALL: &[&dyn Source] =
    &[VSCODE, &devcontainer::DevContainer, &jetbrains::JetBrains, ZED, CLAUDE, CODEX, CURSOR, GEMINI, COPILOT, MCP];

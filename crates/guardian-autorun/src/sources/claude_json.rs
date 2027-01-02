//! `~/.claude.json`: the MCP servers that Claude Code has for every project, and for single ones. It holds much else.

use super::{File, Source, mcp};
use crate::{entry::Entry, json::Json};

pub struct ClaudeJson;

impl Source for ClaudeJson {
    fn id(&self) -> &'static str {
        "claude-code"
    }

    /// Only below the home folder.
    fn places(&self) -> &'static [&'static str] {
        &[]
    }

    /// It grows with every project.
    fn most(&self) -> u64 {
        32 << 20
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let root = json.root()?;
        let mut entries = mcp::servers(self.id(), file, root);
        for (project, settings) in root.get("projects").map(|p| p.object()).unwrap_or_default() {
            entries.extend(mcp::servers(self.id(), file, settings).into_iter().map(|mut entry| {
                entry.title = format!("{}, for {project}", entry.title);
                entry.folder = project.clone().into();
                entry
            }));
        }
        Some(entries)
    }
}

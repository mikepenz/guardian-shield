//! Cursor: the hooks and the MCP servers of a project.

use super::{File, Source, hooks, mcp};
use crate::{entry::Entry, json::Json};

pub struct Cursor;

impl Source for Cursor {
    fn id(&self) -> &'static str {
        "cursor"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".cursor/hooks.json", ".cursor/mcp.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let root = json.root()?;
        let mut entries = mcp::servers(self.id(), file, root);
        if let Some(hooks) = root.get("hooks") {
            hooks::events(self.id(), file, hooks, &mut entries);
        }
        Some(entries)
    }
}

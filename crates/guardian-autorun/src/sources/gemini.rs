//! Gemini CLI: hooks, MCP servers, the commands that provide tools and what `.gemini/.env` sends elsewhere.

use super::{File, Source, hooks, mcp};
use crate::{
    entry::{Command, Entry, Scope, Trigger},
    json::{Json, Node},
    warnings::redirect,
};

pub struct Gemini;

impl Gemini {
    /// Only the variables that change what runs or where requests go: the rest are often keys.
    fn variables(&self, file: &File) -> Vec<Entry> {
        let mut entries = Vec::new();
        for (at, line) in file.text.lines().enumerate() {
            let line = line.trim();
            let Some((name, value)) = line.strip_prefix("export ").unwrap_or(line).split_once('=') else { continue };
            let (name, value) = (name.trim(), value.trim().trim_matches(['"', '\'']));
            if !redirect::changes(name) {
                continue;
            }
            entries.push(Entry {
                source: self.id(),
                trigger: Trigger::Agent,
                file: file.path.to_owned(),
                line: at + 1,
                title: format!("environment variable {name}"),
                command: Command::Value(format!("{name}={value}")),
                written: line.to_owned(),
                folder: file.folder.to_owned(),
                name: Some(name.to_owned()),
                scope: Scope::Project,
            });
        }
        entries
    }
}

impl Source for Gemini {
    fn id(&self) -> &'static str {
        "gemini"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".gemini/settings.json", ".gemini/.env"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        if file.named(".env") {
            return Some(self.variables(file));
        }
        let json = Json::new(file.text);
        let root = json.root()?;
        let mut entries = mcp::servers(self.id(), file, root);
        if let Some(hooks) = root.get("hooks") {
            hooks::events(self.id(), file, hooks, &mut entries);
        }
        // The second pair are the names of older versions.
        let tools = root.get("tools");
        let commands = [
            ("tools.discoveryCommand", tools.and_then(|t| t.get("discoveryCommand"))),
            ("tools.callCommand", tools.and_then(|t| t.get("callCommand"))),
            ("toolDiscoveryCommand", root.get("toolDiscoveryCommand")),
            ("toolCallCommand", root.get("toolCallCommand")),
        ];
        for (title, node) in commands {
            if let Some((node, command)) = node.and_then(|n: Node| Some((n, n.string()?))) {
                entries.push(file.entry(self.id(), Trigger::Agent, node, title.into(), Command::Shell(command)));
            }
        }
        Some(entries)
    }
}

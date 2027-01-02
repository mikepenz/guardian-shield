//! The MCP servers that a project brings for agents and editors to start.

use super::{File, Source};
use crate::{
    entry::{Command, Entry, Trigger},
    json::{Json, Node},
};

pub struct Mcp;

/// The servers under `mcpServers`, or under `servers` as VS Code writes it.
pub fn servers(source: &'static str, file: &File, root: Node) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (name, server) in ["mcpServers", "servers"].iter().filter_map(|key| root.get(key)).flat_map(Node::object) {
        let text = |key: &str| server.get(key).and_then(Node::string);
        let mut add = |title: String, command| entries.push(file.entry(source, Trigger::Agent, server, title, command));
        let title = format!("MCP server “{name}”");
        if let Some(program) = text("command") {
            let environment: Vec<String> = server
                .get("env")
                .map(|env| env.object().into_iter().filter_map(|(n, v)| Some(format!("{n}={}", v.scalar()?))).collect())
                .unwrap_or_default();
            let args: Vec<String> =
                server.get("args").map(|a| a.array().into_iter().filter_map(Node::scalar).collect()).unwrap_or_default();
            // Some write the whole line as the command.
            let command = if args.is_empty() && environment.is_empty() && program.contains(' ') {
                Command::Shell(program)
            } else {
                Command::Program(environment.into_iter().chain([program]).chain(args).collect())
            };
            add(title.clone(), command);
        }
        if let Some(url) = text("url").or_else(|| text("httpUrl")) {
            add(title.clone(), Command::Address(url));
        }
        if let Some(helper) = text("headersHelper") {
            add(format!("headers of {title}"), Command::Shell(helper));
        }
    }
    entries
}

impl Source for Mcp {
    fn id(&self) -> &'static str {
        "mcp"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".mcp.json", ".vscode/mcp.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        Some(servers(self.id(), file, json.root()?))
    }
}

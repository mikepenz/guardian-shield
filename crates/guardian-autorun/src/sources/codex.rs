//! Codex: the hooks and MCP servers of a project. It ignores `notify` and model providers there.

use super::{File, Source, hooks};
use crate::{
    entry::{Command, Entry, Scope, Trigger},
    json::Json,
};
use guardian_format::toml_tree::{self, Node, Value};

pub struct Codex;

fn text(node: &Node, name: &str) -> Option<String> {
    node.get(name)?.text().map(str::to_owned)
}

fn words(node: &Node, name: &str) -> Vec<String> {
    let list = node.get(name).map(Node::list).unwrap_or_default();
    list.iter().filter_map(|n| n.text().map(str::to_owned)).collect()
}

impl Codex {
    fn entry(&self, file: &File, node: &Node, title: String, command: Command) -> Entry {
        let written = file.text.lines().nth(node.line.saturating_sub(1)).unwrap_or_default().to_owned();
        Entry {
            source: self.id(),
            trigger: Trigger::Agent,
            file: file.path.to_owned(),
            line: node.line,
            title,
            command,
            written,
            folder: file.folder.to_owned(),
            name: None,
            scope: file.scope,
        }
    }

    fn handler(&self, file: &File, handler: &Node, event: &str, entries: &mut Vec<Entry>) {
        let command = text(handler, "command");
        let tool = || Some(Command::Value(format!("{}/{}", text(handler, "server")?, text(handler, "tool")?)));
        // The line of the command, and what is not understood is still told.
        let at = handler.get("command").unwrap_or(handler);
        let command = command.map(Command::Shell).or_else(tool).unwrap_or_else(|| Command::Value("a hook of an unknown shape".into()));
        entries.push(self.entry(file, at, format!("{event} hook"), command));
    }

    fn toml(&self, file: &File) -> Option<Vec<Entry>> {
        let document = toml_tree::read(file.text);
        if document.error.is_some() {
            return None;
        }
        let mut entries = Vec::new();
        if let Some(hooks) = document.root.get("hooks") {
            // `state` is where Codex keeps which hooks were trusted.
            for (event, groups) in hooks.entries().into_iter().filter(|(event, _)| *event != "state") {
                let Value::List(groups) = &groups.value else {
                    self.handler(file, groups, event, &mut entries);
                    continue;
                };
                for group in groups {
                    match group.get("hooks") {
                        Some(handlers) => handlers.list().iter().for_each(|h| self.handler(file, h, event, &mut entries)),
                        None => self.handler(file, group, event, &mut entries),
                    }
                }
            }
        }
        for (name, server) in document.root.get("mcp_servers").map(Node::entries).unwrap_or_default() {
            let title = format!("MCP server “{name}”");
            if let Some(program) = text(server, "command") {
                let environment = server.get("env").map(Node::entries).unwrap_or_default();
                let set = environment.into_iter().filter_map(|(n, v)| Some(format!("{n}={}", v.text()?)));
                let all = set.chain([program]).chain(words(server, "args")).collect();
                entries.push(self.entry(file, server, title.clone(), Command::Program(all)));
            }
            if let Some(url) = text(server, "url") {
                entries.push(self.entry(file, server, title, Command::Address(url)));
            }
        }
        // Codex ignores these in a project.
        if file.scope == Scope::Home {
            self.own(file, &document.root, &mut entries);
        }
        Some(entries)
    }

    /// `notify` and the providers of models.
    fn own(&self, file: &File, root: &Node, entries: &mut Vec<Entry>) {
        if let Some(notify) = root.get("notify") {
            let program = words(root, "notify");
            entries.push(self.entry(file, notify, "notify, runs when a turn ends".into(), Command::Program(program)));
        }
        for (name, provider) in root.get("model_providers").map(Node::entries).unwrap_or_default() {
            if let Some((auth, program)) = provider.get("auth").and_then(|a| Some((a, text(a, "command")?))) {
                let all = [program].into_iter().chain(words(auth, "args")).collect();
                let title = format!("command that signs in to model provider “{name}”");
                entries.push(self.entry(file, auth, title, Command::Program(all)));
            }
            if let Some(url) = text(provider, "base_url") {
                let title = format!("server of model provider “{name}”");
                entries.push(self.entry(file, provider, title, Command::Address(url)));
            }
        }
    }
}

impl Source for Codex {
    fn id(&self) -> &'static str {
        "codex"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".codex/config.toml", ".codex/hooks.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        if file.named(".toml") {
            return self.toml(file);
        }
        let json = Json::new(file.text);
        let mut entries = Vec::new();
        if let Some(hooks) = json.root()?.get("hooks") {
            hooks::events(self.id(), file, hooks, &mut entries);
        }
        Some(entries)
    }
}

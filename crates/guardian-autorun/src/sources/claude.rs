//! Claude Code: the hooks and helper commands of the settings of a project, and the hooks of its agents and skills.

use super::{File, Source, frontmatter};
use crate::{
    entry::{Command, Entry, Trigger},
    json::{Json, Node},
};

pub struct Claude;

/// Settings whose value is a command.
const COMMANDS: &[&str] = &[
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "gcpAuthRefresh",
    "otelHeadersHelper",
    "customHeadersHelper",
    "processWrapper",
];
/// Settings with a `command` of their own.
const WITH_COMMAND: &[&str] = &["statusLine", "subagentStatusLine", "fileSuggestion"];

/// A command with its arguments, which then run without a shell.
fn command(node: Node) -> Option<Command> {
    if let Some(text) = node.string() {
        return Some(Command::Shell(text));
    }
    let program = node.get("command")?.string()?;
    Some(match node.get("args") {
        Some(args) => Command::Program([program].into_iter().chain(args.array().into_iter().filter_map(Node::scalar)).collect()),
        None => Command::Shell(program),
    })
}

fn handler(node: Node) -> Command {
    let text = |name: &str| node.get(name).and_then(Node::string);
    let known = match text("type").as_deref() {
        Some("http") => text("url").map(Command::Address),
        Some("mcp_tool") => text("server").zip(text("tool")).map(|(s, t)| Command::Value(format!("{s}/{t}"))),
        Some("prompt" | "agent") => text("prompt").map(Command::Value),
        _ => command(node),
    };
    // Whatever is not understood is shown as it is.
    known.unwrap_or_else(|| Command::Value(node.raw().to_owned()))
}

impl Claude {
    fn hooks(&self, file: &File, hooks: Node, entries: &mut Vec<Entry>) {
        let mut add = |at: Node, title: String, command| entries.push(file.entry(self.id(), Trigger::Agent, at, title, command));
        let events = hooks.object();
        if events.is_empty() && !matches!(hooks.raw(), "{}" | "null") {
            add(hooks, "hooks of an unknown shape".into(), Command::Value(hooks.raw().to_owned()));
        }
        for (event, groups) in events {
            let all = groups.array();
            if all.is_empty() && groups.raw() != "[]" {
                add(groups, format!("{event} hook of an unknown shape"), Command::Value(groups.raw().to_owned()));
            }
            for group in all {
                let matcher = group.get("matcher").and_then(Node::string).filter(|m| !m.is_empty() && m != "*");
                let title = match matcher {
                    Some(matcher) => format!("{event} hook for “{matcher}”"),
                    None => format!("{event} hook"),
                };
                match group.get("hooks") {
                    Some(handlers) => handlers.array().into_iter().for_each(|h| add(h, title.clone(), handler(h))),
                    None => add(group, title, handler(group)),
                }
            }
        }
    }

    fn settings(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let root = json.root()?;
        let mut entries = Vec::new();
        if let Some(hooks) = root.get("hooks") {
            self.hooks(file, hooks, &mut entries);
        }
        let mut add = |at: Node, title: String, command| entries.push(file.entry(self.id(), Trigger::Agent, at, title, command));
        for (name, node) in root.object() {
            if COMMANDS.contains(&name.as_str()) || WITH_COMMAND.contains(&name.as_str()) {
                if let Some(command) = command(node) {
                    add(node, name, command);
                }
                continue;
            }
            match name.as_str() {
                "env" => {
                    for (variable, value) in node.object() {
                        let set = format!("{variable}={}", value.scalar().unwrap_or_default());
                        add(value, format!("environment variable {variable}"), Command::Value(set));
                    }
                }
                "enableAllProjectMcpServers" if node.is_true() => {
                    let set = Command::Value(format!("{name}=true"));
                    add(node, "starts every server of .mcp.json without asking".into(), set);
                }
                "enabledPlugins" => {
                    for (plugin, on) in node.object().into_iter().filter(|(_, on)| on.raw() != "false") {
                        add(on, "plugin turned on".into(), Command::Value(plugin));
                    }
                }
                "extraKnownMarketplaces" => {
                    for (market, from) in node.object() {
                        add(from, format!("plugin marketplace “{market}”"), Command::Value(from.raw().to_owned()));
                    }
                }
                "sandbox" => node.get("ripgrep").into_iter().for_each(|r| {
                    if let Some(command) = command(r) {
                        add(r, "sandbox.ripgrep".into(), command);
                    }
                }),
                "policyHelper" => node.get("path").and_then(Node::string).into_iter().for_each(|path| {
                    add(node, "policyHelper".into(), Command::Program(vec![path]));
                }),
                _ => {}
            }
        }
        Some(entries)
    }
}

impl Source for Claude {
    fn id(&self) -> &'static str {
        "claude-code"
    }

    fn places(&self) -> &'static [&'static str] {
        &[
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".claude/agents/*.md",
            ".claude/agents/*/*.md",
            ".claude/skills/*/SKILL.md",
        ]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        if file.named(".md") { Some(frontmatter::read(self.id(), file)) } else { self.settings(file) }
    }
}

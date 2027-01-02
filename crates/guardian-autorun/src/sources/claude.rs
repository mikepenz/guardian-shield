//! Claude Code: the hooks and helper commands of the settings of a project, and the hooks of its agents and skills.

use super::{
    File, Source, frontmatter,
    hooks::{self, command},
};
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

impl Claude {
    fn settings(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let root = json.root()?;
        let mut entries = Vec::new();
        if let Some(hooks) = root.get("hooks") {
            hooks::events(self.id(), file, hooks, &mut entries);
        }
        let mut add = |at: Node, title: String, command, name: Option<String>| {
            let mut entry = file.entry(self.id(), Trigger::Agent, at, title, command);
            entry.name = name;
            entries.push(entry);
        };
        for (name, node) in root.object() {
            if COMMANDS.contains(&name.as_str()) || WITH_COMMAND.contains(&name.as_str()) {
                if let Some(command) = command(node) {
                    add(node, name, command, None);
                }
                continue;
            }
            match name.as_str() {
                "env" => {
                    for (variable, value) in node.object() {
                        let set = format!("{variable}={}", value.scalar().unwrap_or_default());
                        add(value, format!("environment variable {variable}"), Command::Value(set), Some(variable));
                    }
                }
                "enableAllProjectMcpServers" if node.is_true() => {
                    let set = Command::Value(format!("{name}=true"));
                    add(node, "starts every server of .mcp.json without asking".into(), set, None);
                }
                "enabledPlugins" => {
                    for (plugin, on) in node.object().into_iter().filter(|(_, on)| on.raw() != "false") {
                        add(on, "plugin turned on".into(), Command::Value(plugin), None);
                    }
                }
                "extraKnownMarketplaces" => {
                    for (market, from) in node.object() {
                        add(from, format!("plugin marketplace “{market}”"), Command::Value(from.raw().to_owned()), None);
                    }
                }
                "sandbox" => node.get("ripgrep").into_iter().for_each(|r| {
                    if let Some(command) = command(r) {
                        add(r, "sandbox.ripgrep".into(), command, None);
                    }
                }),
                "policyHelper" => node.get("path").and_then(Node::string).into_iter().for_each(|path| {
                    add(node, "policyHelper".into(), Command::Program(vec![path]), None);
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

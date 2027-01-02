//! AI tools: their settings, the servers they are given and the tokens they sign in with.

use super::{
    Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;

fn names_servers(name: &str) -> bool {
    matches!(name, "mcp.json" | ".mcp.json" | "settings.local.json")
}

pub const AGENTS: Tool = Tool::new(
    "ai-tools",
    "AI tool",
    &[
        Place::File(".claude.json"),
        Place::File(".claude/settings.json"),
        Place::File(".claude/settings.local.json"),
        Place::File("Library/Application Support/Claude/claude_desktop_config.json"),
        Place::File(".cursor/mcp.json"),
        Place::File("Library/Application Support/Code/User/mcp.json"),
        Place::File(".copilot/mcp-config.json"),
        Place::File(".codex/auth.json"),
        Place::File(".codex/config.toml"),
        Place::File(".gemini/.env"),
        Place::File(".gemini/settings.json"),
        Place::File(".cache/huggingface/token"),
        Place::InProjects(names_servers),
    ],
    settings,
    &[(
        "Many of these tools can take a variable instead, written as `${NAME}`, or ask for the secret when they start. Put that in the file, and start the tool through the password manager.",
        None,
    )],
    "Where the secret was issued, make a new one, put it into the item and revoke the old one.",
).ranked(Rank::Paid)
.large();

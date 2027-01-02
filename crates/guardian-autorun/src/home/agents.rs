//! The settings that the person has for agents and editors, which count in every project.

use crate::sources::{self, Source};

/// The editors of the VS Code kind, by the name of their folder.
const VSCODE: &[&str] = &["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf"];

/// Which source reads which file below the home folder.
pub fn places() -> Vec<(&'static dyn Source, String)> {
    let mut all: Vec<(&'static dyn Source, String)> = Vec::new();
    // These are kept as in a project.
    for source in [sources::CLAUDE, sources::CODEX, sources::CURSOR, sources::GEMINI, sources::MCP] {
        all.extend(source.places().iter().map(|place| (source, (*place).to_owned())));
    }
    for (source, place) in [
        (sources::CODEX, ".codex/*.config.toml"),
        (sources::COPILOT, ".copilot/hooks/*.json"),
        (sources::COPILOT, ".copilot/settings.json"),
        (sources::ZED, ".config/zed/tasks.json"),
        (sources::MCP, "Library/Application Support/Claude/claude_desktop_config.json"),
        (sources::CLAUDE_JSON, ".claude.json"),
    ] {
        all.push((source, place.to_owned()));
    }
    for app in VSCODE {
        for user in [format!("Library/Application Support/{app}/User"), format!("Library/Application Support/{app}/User/profiles/*")] {
            all.push((sources::VSCODE, format!("{user}/tasks.json")));
            all.push((sources::MCP, format!("{user}/mcp.json")));
        }
    }
    all
}

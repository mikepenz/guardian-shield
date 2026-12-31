//! Claude Code keeps every conversation as lines of JSON, with what a tool printed, what was pasted and copies of the
//! files it changed next to them.

use super::{Agent, Store, first_part};
use std::path::Path;

pub const CLAUDE: Agent = Agent {
    title: "Claude Code",
    stores: &[
        Store { path: ".claude/projects", conversation: of_project },
        // Each record names its conversation.
        Store::records(".claude/history.jsonl"),
        Store { path: ".claude/file-history", conversation: first_part },
        Store::records(".claude/paste-cache"),
        Store::records(".claude/shell-snapshots"),
        Store::records(".claude/backups"),
        Store::records(".claude/debug"),
    ],
    session: &["/sessionId"],
    folder: &["/cwd", "/project"],
    time: &["/timestamp"],
};

/// `<project>/<id>.jsonl`, and what belongs to it in `<project>/<id>/`. Memory belongs to no conversation.
fn of_project(below: &Path) -> Option<String> {
    let name = below.components().nth(1)?.as_os_str().to_str()?;
    (name != "memory").then(|| name.strip_suffix(".jsonl").unwrap_or(name).to_owned())
}

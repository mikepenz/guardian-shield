//! Gemini CLI keeps conversations, prompts and what tools printed in a folder for each project.

use super::{Agent, Store};
use std::path::Path;

pub const GEMINI: Agent = Agent {
    title: "Gemini CLI",
    stores: &[Store { path: ".gemini/tmp", conversation: of_project }],
    session: &["/sessionId"],
    folder: &["/directories/0"],
    time: &["/timestamp", "/startTime"],
};

/// `<project>/chats/<id>.jsonl`, what belongs to it in `<project>/chats/<id>/`, and `<project>/tool-outputs/<id>/`.
fn of_project(below: &Path) -> Option<String> {
    let mut parts = below.components().skip(1).filter_map(|p| p.as_os_str().to_str());
    let (kind, name) = (parts.next()?, parts.next()?);
    matches!(kind, "chats" | "tool-outputs").then(|| name.split('.').next().unwrap_or(name).to_owned())
}

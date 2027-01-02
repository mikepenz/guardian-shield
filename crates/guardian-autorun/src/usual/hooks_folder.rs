//! Hooks that lie in a folder of the repository, such as `.husky` or `.githooks`, where they are seen with the rest.

use crate::{entry::Command, warnings::Seen};
use std::path::{Component, Path};

pub fn look(seen: &Seen) -> Option<&'static str> {
    if seen.entry.name.as_deref() != Some("core.hookspath") {
        return None;
    }
    let Command::Value(path) = &seen.entry.command else { return None };
    let inside = Path::new(path).components().all(|part| matches!(part, Component::Normal(p) if p != "~") || part == Component::CurDir);
    inside.then_some("hooks kept in the repository")
}

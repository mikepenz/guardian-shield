//! The watcher for changes that is built into Git.

use crate::{entry::Command, warnings::Seen};

pub fn look(seen: &Seen) -> Option<&'static str> {
    let built_in = seen.entry.name.as_deref() == Some("core.fsmonitor") && matches!(seen.entry.command, Command::Value(_));
    built_in.then_some("the file watcher of Git")
}

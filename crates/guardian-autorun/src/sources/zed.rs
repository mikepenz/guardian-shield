//! Zed: tasks that run by themselves on an event, of which there is one, a new worktree.

use super::{File, Source, hooks::environment};
use crate::{
    entry::{Command, Entry, Trigger},
    json::{Json, Node},
    shell::quoted,
};

pub struct Zed;

impl Source for Zed {
    fn id(&self) -> &'static str {
        "zed"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".zed/tasks.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let mut entries = Vec::new();
        for task in json.root()?.array() {
            let by_itself = task.get("hooks").is_some_and(|h| h.array().iter().any(|on| on.string().is_some()));
            let Some(mut line) = task.get("command").and_then(Node::string).filter(|_| by_itself) else { continue };
            for arg in task.get("args").map(Node::array).unwrap_or_default().into_iter().filter_map(Node::scalar) {
                line.push(' ');
                line.push_str(&quoted(&arg));
            }
            for set in environment(task).into_iter().rev() {
                let (name, value) = set.split_once('=').unwrap_or((&set, ""));
                line = format!("{name}={} {line}", quoted(value));
            }
            let label = task.get("label").and_then(Node::string).unwrap_or_else(|| "without a name".into());
            let title = format!("Zed task “{label}”, runs by itself when a worktree is made");
            entries.push(file.entry(self.id(), Trigger::Folder, task, title, Command::Shell(line)));
        }
        Some(entries)
    }
}

//! Dev containers: of all their commands, `initializeCommand` is the one that runs on the Mac itself.

use super::{File, Source, hooks::command};
use crate::{
    entry::{Command, Entry, Trigger},
    json::{Json, Node},
};

pub struct DevContainer;

impl Source for DevContainer {
    fn id(&self) -> &'static str {
        "devcontainer"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".devcontainer.json", ".devcontainer/devcontainer.json", ".devcontainer/*/devcontainer.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let mut entries = Vec::new();
        let Some(initialize) = json.root()?.get("initializeCommand") else { return Some(entries) };
        let mut add = |node: Node| {
            // A list is a program with its arguments, a text is a line for a shell.
            let command = match command(node) {
                Some(command) => command,
                None if node.raw().starts_with('[') => Command::Program(node.array().into_iter().filter_map(Node::scalar).collect()),
                None => Command::Value(node.raw().to_owned()),
            };
            let title = "initializeCommand of the dev container, runs on this Mac".to_owned();
            entries.push(file.entry(self.id(), Trigger::Folder, node, title, command));
        };
        // Several can be named, which then run side by side.
        match initialize.raw().starts_with('{') {
            true => initialize.object().into_iter().for_each(|(_, node)| add(node)),
            false => add(initialize),
        }
        Some(entries)
    }
}

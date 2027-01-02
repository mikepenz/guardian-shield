//! Hooks, which several agents write alike: by the event, as groups with a matcher and their handlers, or as a list of
//! handlers.

use super::File;
use crate::{
    entry::{Command, Entry, Trigger},
    json::Node,
    shell::quoted,
};

/// A command with its arguments, which then run without a shell.
pub fn command(node: Node) -> Option<Command> {
    if let Some(text) = node.string() {
        return Some(Command::Shell(text));
    }
    let program = node.get("command")?.string()?;
    Some(match node.get("args") {
        Some(args) => Command::Program([program].into_iter().chain(args.array().into_iter().filter_map(Node::scalar)).collect()),
        None => Command::Shell(program),
    })
}

/// The variables that are set for a command, as `NAME=value`.
pub fn environment(node: Node) -> Vec<String> {
    let set = node.get("env").map(|env| env.object()).unwrap_or_default();
    set.into_iter().filter_map(|(name, value)| Some(format!("{name}={}", value.scalar()?))).collect()
}

/// The command with its variables in front, as a shell would set them.
fn with(command: Command, environment: Vec<String>) -> Command {
    match command {
        Command::Shell(line) if !environment.is_empty() => {
            let set: Vec<String> = environment
                .iter()
                .map(|set| set.split_once('=').map_or_else(|| set.clone(), |(name, value)| format!("{name}={}", quoted(value))))
                .collect();
            Command::Shell(format!("{} {line}", set.join(" ")))
        }
        Command::Program(words) => Command::Program(environment.into_iter().chain(words).collect()),
        command => command,
    }
}

/// What a handler runs. The agents name their keys differently.
pub fn handler(node: Node) -> Command {
    let text = |name: &str| node.get(name).and_then(Node::string);
    let known = match text("type").as_deref() {
        Some("http") => text("url").map(Command::Address),
        Some("mcp_tool") => text("server").zip(text("tool")).map(|(s, t)| Command::Value(format!("{s}/{t}"))),
        Some("prompt" | "agent") => text("prompt").map(Command::Value),
        // What is for macOS stands before what is for all systems.
        _ => text("osx")
            .or_else(|| text("bash"))
            .map(Command::Shell)
            .or_else(|| {
                let args = node.get("args").map(|a| a.array().into_iter().filter_map(Node::scalar).collect::<Vec<_>>());
                Some(Command::Program([text("exec")?].into_iter().chain(args.unwrap_or_default()).collect()))
            })
            .or_else(|| command(node))
            .or_else(|| text("url").map(Command::Address)),
    };
    // Whatever is not understood is shown as it is.
    with(known.unwrap_or_else(|| Command::Value(node.raw().to_owned())), environment(node))
}

/// The hooks of `{ "Event": [ … ] }`.
pub fn events(source: &'static str, file: &File, hooks: Node, entries: &mut Vec<Entry>) {
    let mut add = |at: Node, event: &str, title: String, command| {
        // Cursor has an event for a folder that is opened.
        let trigger = if event == "workspaceOpen" { Trigger::Folder } else { Trigger::Agent };
        entries.push(file.entry(source, trigger, at, title, command));
    };
    let events = hooks.object();
    if events.is_empty() && !matches!(hooks.raw(), "{}" | "null") {
        add(hooks, "", "hooks of an unknown shape".into(), Command::Value(hooks.raw().to_owned()));
    }
    for (event, groups) in events {
        let all = groups.array();
        if all.is_empty() && groups.raw() != "[]" {
            add(groups, &event, format!("{event} hook of an unknown shape"), Command::Value(groups.raw().to_owned()));
        }
        for group in all {
            let matcher = group.get("matcher").and_then(Node::string).filter(|m| !m.is_empty() && m != "*");
            let title = match matcher {
                Some(matcher) => format!("{event} hook for “{matcher}”"),
                None => format!("{event} hook"),
            };
            match group.get("hooks") {
                Some(handlers) => handlers.array().into_iter().for_each(|h| add(h, &event, title.clone(), handler(h))),
                None => add(group, &event, title, handler(group)),
            }
        }
    }
}

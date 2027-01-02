//! Tasks of VS Code and the editors made from it that run when a folder is opened, and those that they depend on.

use super::{File, Source};
use crate::{
    MOST_ENTRIES,
    entry::{Command, Entry, Trigger},
    json::{Json, Node},
    shell::quoted,
};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};

pub struct VsCode;

/// A task may be given a program as a text, as `{ "value": … }` or as a list of both.
fn word(node: Node) -> Option<String> {
    match node.get("value") {
        Some(value) => word(value),
        None if node.raw().starts_with('[') => Some(node.array().into_iter().filter_map(word).collect::<Vec<_>>().join(" ")),
        None => node.scalar(),
    }
}

fn label(task: Node) -> Option<String> {
    let named = task.get("label").or_else(|| task.get("taskName")).and_then(Node::string);
    // Tasks for npm scripts are known by these without a label.
    named.or_else(|| Some(format!("npm: {}", task.get("script")?.string()?)))
}

fn depends_on(task: Node) -> Vec<String> {
    let Some(needed) = task.get("dependsOn") else { return Vec::new() };
    let all = if needed.raw().starts_with('[') { needed.array() } else { vec![needed] };
    all.into_iter().filter_map(Node::string).collect()
}

fn on_open(task: Node) -> bool {
    let here = |of: Node| of.get("runOptions").and_then(|o| o.get("runOn")).and_then(Node::string).is_some_and(|on| on == "folderOpen");
    here(task) || task.get("osx").is_some_and(here)
}

/// What a task runs, from the parts of the file for all tasks and for this one, on this system last.
#[derive(Clone, Copy, Default)]
struct Runs<'a> {
    kind: Option<Node<'a>>,
    command: Option<Node<'a>>,
    args: Option<Node<'a>>,
    script: Option<Node<'a>>,
    path: Option<Node<'a>>,
    cwd: Option<Node<'a>>,
    env: Option<Node<'a>>,
    shell: Option<Node<'a>>,
}

impl<'a> Runs<'a> {
    /// Each part is gone over once, as the one for all tasks can be the whole file.
    fn apply(&mut self, part: Node<'a>) {
        for (name, node) in part.object() {
            match name.as_str() {
                "type" => self.kind = Some(node),
                "command" => self.command = Some(node),
                "args" => self.args = Some(node),
                "script" => self.script = Some(node),
                "path" => self.path = Some(node),
                "options" => {
                    for (option, node) in node.object() {
                        match option.as_str() {
                            "cwd" => self.cwd = Some(node),
                            "env" => self.env = Some(node),
                            "shell" => self.shell = Some(node),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// What runs and where. `None` for a task that only runs others.
fn command(file: &File, task: Node, runs: Runs) -> Option<(Command, PathBuf)> {
    let here = |text: &str| text.replace("${workspaceFolder}", &file.folder.to_string_lossy());
    let kind = runs.kind.and_then(Node::string).unwrap_or_else(|| "shell".into());
    let mut folder = runs.cwd.and_then(Node::string).map(|cwd| file.folder.join(here(&cwd)));
    let environment: Vec<String> = runs
        .env
        .map(|env| env.object().into_iter().filter_map(|(name, v)| Some(format!("{name}={}", v.scalar()?))).collect())
        .unwrap_or_default();
    let args: Vec<String> = runs.args.map(|a| a.array().into_iter().filter_map(word).collect()).unwrap_or_default();
    let mut text = match (kind.as_str(), runs.command.and_then(word)) {
        ("npm", _) => {
            folder = folder.or_else(|| Some(file.folder.join(runs.path?.string()?)));
            format!("npm run {}", quoted(&runs.script?.string()?))
        }
        ("process", Some(program)) => {
            let words = environment.into_iter().chain([program]).chain(args).collect();
            return Some((Command::Program(words), folder.unwrap_or_else(|| file.folder.to_owned())));
        }
        (_, Some(mut line)) => {
            args.iter().for_each(|a| {
                line.push(' ');
                line.push_str(&quoted(a));
            });
            line
        }
        _ if task.get("dependsOn").is_some() => return None,
        _ => return Some((Command::Value(format!("a task of the type “{kind}”")), file.folder.to_owned())),
    };
    for set in environment.iter().rev() {
        let (name, value) = set.split_once('=').unwrap_or((set, ""));
        text = format!("{name}={} {text}", quoted(value));
    }
    let folder = folder.unwrap_or_else(|| file.folder.to_owned());
    // A task can bring a shell of its own.
    let command = match runs.shell.and_then(|s| Some((s.get("executable")?.string()?, s.get("args")))) {
        Some((program, args)) => {
            let args = args.map(|a| a.array().into_iter().filter_map(Node::string).collect()).unwrap_or_else(Vec::new);
            let mut words = vec![program];
            words.extend(args.into_iter().filter(|a| a != "-c"));
            words.extend(["-c".to_owned(), text]);
            Command::Program(words)
        }
        None => Command::Shell(text),
    };
    Some((command, folder))
}

impl Source for VsCode {
    fn id(&self) -> &'static str {
        "vscode"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".vscode/tasks.json", "*.code-workspace"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let mut root = json.root()?;
        if file.named(".code-workspace") {
            let Some(tasks) = root.get("tasks") else { return Some(Vec::new()) };
            root = tasks;
        }
        let system = root.get("osx");
        let lists = [Some(root), system].into_iter().flatten();
        let tasks: Vec<Node> = lists.filter_map(|of| of.get("tasks")).flat_map(Node::array).collect();
        let mut named: HashMap<String, Vec<usize>> = HashMap::new();
        tasks.iter().enumerate().filter_map(|(i, t)| Some((label(*t)?, i))).for_each(|(l, i)| named.entry(l).or_default().push(i));
        let mut all = Runs::default();
        all.apply(root);
        system.into_iter().for_each(|part| all.apply(part));

        let mut open: Vec<(usize, bool)> = (0..tasks.len()).filter(|&i| on_open(tasks[i])).map(|i| (i, true)).collect();
        open.reverse();
        let mut seen: BTreeSet<usize> = open.iter().map(|(i, _)| *i).collect();
        let mut entries = Vec::new();
        // One more than is looked at, which tells that there are more.
        while let Some((index, by_itself)) = open.pop().filter(|_| entries.len() <= MOST_ENTRIES) {
            let task = tasks[index];
            // Each name is followed once.
            for other in depends_on(task).iter().filter_map(|name| named.remove(name)).flatten() {
                if seen.insert(other) {
                    open.push((other, false));
                }
            }
            let mut runs = all;
            runs.apply(task);
            task.get("osx").into_iter().for_each(|part| runs.apply(part));
            let Some((command, folder)) = command(file, task, runs) else { continue };
            let name = label(task).unwrap_or_else(|| "without a name".into());
            let when = if by_itself { "runs when the folder opens" } else { "needed by a task that runs when the folder opens" };
            let mut entry = file.entry(self.id(), Trigger::Folder, task, format!("task “{name}”, {when}"), command);
            entry.folder = folder;
            entries.push(entry);
        }
        Some(entries)
    }
}

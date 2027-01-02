//! JetBrains IDEs: the startup tasks of a project, with the shell script of their run configuration, and file watchers.
//!
//! The shapes of these files are not documented. What is not as expected is listed by what it names.

use super::{File, Source, xml};
use crate::{
    entry::{Command, Entry, Scope, Trigger},
    files,
};
use std::collections::HashMap;

pub struct JetBrains;

/// Run configurations that are looked up for one project.
const MOST_CONFIGURATIONS: usize = 100;

/// What a run configuration of a shell script runs, by its name.
fn scripts(text: &str, all: &mut HashMap<String, String>) {
    let (mut name, mut options) = (None, HashMap::new());
    for tag in xml::tags(text) {
        match (tag.name, tag.closing) {
            ("configuration", false) => (name, options) = (tag.attribute("name"), HashMap::new()),
            ("option", false) => {
                if let Some(key) = tag.attribute("name") {
                    options.insert(key, tag.attribute("value").unwrap_or_default());
                }
            }
            ("configuration", true) => {
                let text = |key: &str| options.get(key).cloned().filter(|v| !v.is_empty());
                let file = text("SCRIPT_PATH").filter(|_| options.get("EXECUTE_SCRIPT_FILE").is_none_or(|v| v != "false"));
                let run = match file {
                    Some(path) => Some(format!("{} {path}", text("INTERPRETER_PATH").unwrap_or_else(|| "sh".into()))),
                    None => text("SCRIPT_TEXT"),
                };
                if let Some((name, run)) = name.take().zip(run) {
                    all.insert(name, run);
                }
            }
            _ => {}
        }
    }
}

impl JetBrains {
    fn entry(&self, file: &File, line: usize, title: String, command: Command) -> Entry {
        let written = file.text.lines().nth(line.saturating_sub(1)).unwrap_or_default().to_owned();
        let (path, folder) = (file.path.to_owned(), file.folder.to_owned());
        let (source, trigger) = (self.id(), Trigger::Folder);
        Entry { source, trigger, file: path, line, title, command, written, folder, name: None, scope: Scope::Project }
    }

    /// The shell scripts of the run configurations of the project.
    fn configurations(&self, file: &File) -> HashMap<String, String> {
        let mut all = HashMap::new();
        scripts(file.text, &mut all);
        let idea = file.folder.join(".idea");
        let listed = std::fs::read_dir(idea.join("runConfigurations")).into_iter().flatten().filter_map(Result::ok);
        let shared = listed.map(|e| e.path()).take(MOST_CONFIGURATIONS);
        for path in shared.chain([idea.join("workspace.xml")]).filter(|p| p != file.path) {
            if let Ok(Some(text)) = files::settings(&path, file.within) {
                scripts(&text, &mut all);
            }
        }
        all
    }

    fn startup(&self, file: &File) -> Vec<Entry> {
        let mut named = Vec::new();
        let mut inside = false;
        for tag in xml::tags(file.text) {
            if tag.name == "component" {
                inside = !tag.closing && tag.attribute("name").is_some_and(|n| n.starts_with("ProjectStartup"));
            } else if inside
                && !tag.closing
                && let Some(name) = tag.attribute("name").or_else(|| tag.attribute("id"))
            {
                named.push((tag.line, name));
            }
        }
        if named.is_empty() {
            return Vec::new();
        }
        let scripts = self.configurations(file);
        named
            .into_iter()
            .map(|(line, name)| {
                let command = match scripts.get(&name) {
                    Some(script) => Command::Shell(script.clone()),
                    None => Command::Value(format!("the run configuration “{name}”")),
                };
                self.entry(file, line, format!("startup task “{name}”"), command)
            })
            .collect()
    }

    fn watchers(&self, file: &File) -> Vec<Entry> {
        let mut entries = Vec::new();
        let (mut open, mut options) = (None, HashMap::new());
        for tag in xml::tags(file.text) {
            match (tag.name, tag.closing) {
                ("TaskOptions", false) => {
                    open = (tag.attribute("isEnabled").as_deref() != Some("false")).then_some(tag.line);
                    options = HashMap::new();
                }
                ("option", false) => {
                    if let Some(key) = tag.attribute("name") {
                        options.insert(key, tag.attribute("value").unwrap_or_default());
                    }
                }
                ("TaskOptions", true) => {
                    let Some(line) = open.take() else { continue };
                    let text = |key: &str| options.get(key).cloned().unwrap_or_default();
                    let command = format!("{} {}", text("program"), text("arguments"));
                    let title = format!("file watcher “{}”, runs when files change", text("name"));
                    entries.push(self.entry(file, line, title, Command::Shell(command.trim().to_owned())));
                }
                _ => {}
            }
        }
        entries
    }
}

impl Source for JetBrains {
    fn id(&self) -> &'static str {
        "jetbrains"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".idea/startup.xml", ".idea/workspace.xml", ".idea/watcherTasks.xml"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let watchers = file.named("watchertasks.xml");
        Some(if watchers { self.watchers(file) } else { self.startup(file) })
    }
}

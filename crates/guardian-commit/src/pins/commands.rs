//! Commands that ask for `@latest`, in workflows, shell scripts and files that build containers. The scripts of a
//! `package.json` are read with the rest of that file.

use super::{Rule, actions::is_workflow};
use guardian_registry::{Open, pins::latest_in};

pub struct Commands;

impl Rule for Commands {
    fn kind(&self) -> &'static str {
        "unpinned command"
    }
    fn reads(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or_default();
        is_workflow(path)
            || [".sh", ".bash", ".zsh", ".dockerfile", ".Dockerfile"].iter().any(|e| name.ends_with(e))
            || matches!(name, "Dockerfile" | "Containerfile")
            || name.starts_with("Dockerfile.")
    }
    fn open(&self, _path: &str, text: &str) -> Vec<Open> {
        text.lines()
            .enumerate()
            .flat_map(|(at, line)| {
                let line = line.trim();
                // Comments say nothing, and what a workflow uses has a rule of its own.
                let step = line.strip_prefix("- ").unwrap_or(line);
                let command =
                    if line.starts_with('#') || step.starts_with("uses:") { "" } else { line.split(" #").next().unwrap_or_default() };
                latest_in(command).into_iter().map(move |name| Open::new(at + 1, name, "latest"))
            })
            .collect()
    }
}

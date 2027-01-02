//! The hooks and the permission mode in the front matter of an agent or a skill. It is YAML, of which only as much is
//! read as it takes to find the commands. What has hooks and no command that can be told is shown as a whole.

use super::File;
use crate::entry::{Command, Entry, Scope, Trigger};

/// A value without the quotes around it.
fn value(text: &str) -> String {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    match serde_json::from_str::<String>(text) {
        Ok(plain) => plain,
        Err(_) => text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text).to_owned(),
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

pub fn read(source: &'static str, file: &File) -> Vec<Entry> {
    let mut lines = file.text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let lines: Vec<&str> = lines.take_while(|l| l.trim_end() != "---").collect();
    let what = if file.named("skill.md") { "a skill" } else { "an agent" };
    // The first line of the front matter is the second of the file.
    let entry = |at: usize, title: String, command: Command, written: String| {
        let (line, path, folder) = (at + 2, file.path.to_owned(), file.folder.to_owned());
        let trigger = Trigger::Agent;
        Entry { source, trigger, file: path, line, title, command, written, folder, name: None, scope: Scope::Project }
    };
    let mut entries = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if let Some(mode) = line.strip_prefix("permissionMode:") {
            let set = Command::Value(format!("permissionMode={}", value(mode)));
            entries.push(entry(at, format!("permission mode of {what}"), set, (*line).to_owned()));
        }
        if !line.starts_with("hooks:") {
            continue;
        }
        let block: Vec<&str> =
            lines[at + 1..].iter().take_while(|l| l.trim().is_empty() || indent(l) > 0 || l.starts_with('-')).copied().collect();
        let before = entries.len();
        for (below, line) in block.iter().enumerate() {
            let text = line.trim_start().trim_start_matches("- ").trim_start();
            let (name, rest) = text.split_once(':').unwrap_or_default();
            if !matches!(name, "command" | "url") {
                continue;
            }
            let (rest, own) = (rest.trim(), line.len() - text.len());
            // Lines below that are indented further go on with it.
            let folded = rest.starts_with(['|', '>']) || rest.is_empty();
            let more: Vec<&str> =
                block[below + 1..].iter().take_while(|l| l.trim().is_empty() || indent(l) > own).map(|l| l.trim()).collect();
            let joined = if folded { more.join("\n") } else { [value(rest)].into_iter().chain(plain_follows(&more)).collect() };
            let command = match name {
                "url" => Command::Address(joined),
                _ => match args(&more) {
                    Some(args) => Command::Program([joined].into_iter().chain(args).collect()),
                    None => Command::Shell(joined),
                },
            };
            let written = std::iter::once(*line).chain(block[below + 1..].iter().take(more.len()).copied()).collect::<Vec<_>>();
            entries.push(entry(at + 1 + below, format!("hook of {what}"), command, written.join("\n")));
        }
        let rest = line["hooks:".len()..].trim();
        if entries.len() == before && (!block.is_empty() || !matches!(rest, "" | "{}")) {
            let all = format!("{rest}\n{}", block.join("\n"));
            entries.push(entry(at, format!("hooks of {what}"), Command::Value(all.trim().to_owned()), (*line).to_owned()));
        }
    }
    entries
}

/// Lines that go on with a plain value: those before the next name.
fn plain_follows(more: &[&str]) -> Vec<String> {
    let next = |l: &&&str| !l.split_once(':').is_some_and(|(name, _)| name.chars().all(|c| c.is_ascii_alphabetic()));
    more.iter().take_while(next).map(|l| format!(" {l}")).collect()
}

/// `args: ["a", "b"]` after a command.
fn args(more: &[&str]) -> Option<Vec<String>> {
    let list = more.iter().find_map(|l| l.strip_prefix("args:"))?.trim();
    let inner = list.strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.split(',').map(value).collect())
}

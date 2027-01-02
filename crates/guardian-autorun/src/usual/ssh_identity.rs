//! Choosing the key of `ssh` for a repository, and nothing else.

use crate::{entry::Command, shell, warnings::Seen};

pub fn look(seen: &Seen) -> Option<&'static str> {
    let (Some("core.sshcommand"), Command::Shell(line)) = (seen.entry.name.as_deref(), &seen.entry.command) else { return None };
    let pipelines = shell::parse(line);
    let [pipeline] = pipelines.as_slice() else { return None };
    let [simple] = pipeline.as_slice() else { return None };
    let mut words = simple.words.iter().map(String::as_str);
    if words.next() != Some("ssh") || !simple.writes.is_empty() || !simple.substitutions.is_empty() {
        return None;
    }
    while let Some(word) = words.next() {
        match word {
            "-i" => drop(words.next()?),
            "-o" if words.next().is_some_and(|o| o.eq_ignore_ascii_case("IdentitiesOnly=yes")) => {}
            _ => return None,
        }
    }
    Some("a chosen SSH key")
}

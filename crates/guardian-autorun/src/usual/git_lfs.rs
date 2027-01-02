//! Git LFS: its filters and the hooks it writes.

use crate::{entry::Command, runs::Content, warnings::Seen};

const FILTERS: &[(&str, &[&str])] = &[
    ("filter.lfs.clean", &["git-lfs clean -- %f"]),
    ("filter.lfs.smudge", &["git-lfs smudge -- %f", "git-lfs smudge --skip -- %f"]),
    ("filter.lfs.process", &["git-lfs filter-process", "git-lfs filter-process --skip"]),
];
const HOOKS: &[&str] = &["post-checkout", "post-commit", "post-merge", "pre-push"];
const NAME: Option<&str> = Some("Git LFS");
/// What prints the message when `git-lfs` is missing: `echo` in older versions of Git LFS, `printf` in newer ones.
const SAYS: &[&str] = &["echo >&2 ", r#"printf >&2 "\n%s\n\n" "#];

/// Only the two lines that `git lfs install` writes.
fn its_hook(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let [check, call] = lines[..] else { return false };
    let starts = "command -v git-lfs >/dev/null 2>&1 || { ";
    let ends = "; exit 2; }";
    // Between them is one text in quotes, which nothing can be hidden behind.
    let said = check.strip_prefix(starts).and_then(|rest| SAYS.iter().find_map(|says| rest.strip_prefix(says)));
    let message = said.and_then(|rest| rest.strip_suffix(ends));
    let quoted =
        message.is_some_and(|m| m.strip_prefix('"').and_then(|m| m.strip_suffix('"')).is_some_and(|m| !m.contains(['"', '$', '`'])));
    quoted && HOOKS.iter().any(|h| call == format!("git lfs {h} \"$@\""))
}

pub fn look(seen: &Seen) -> Option<&'static str> {
    if let Some(key) = &seen.entry.name {
        let Command::Shell(line) = &seen.entry.command else { return None };
        return FILTERS.iter().any(|(name, all)| name == key && all.contains(&line.as_str())).then_some(NAME?);
    }
    let [run] = seen.runs else { return None };
    match &run.content {
        Content::File { bytes, .. } if seen.entry.source == "git" && its_hook(&String::from_utf8_lossy(bytes)) => NAME,
        _ => None,
    }
}

//! The shapes that warn, each in a module of its own. A rule says why it warns, or nothing. It guesses: what it passes
//! over is not thereby safe.

mod crossed;
mod disguised;
mod fetch_run;
mod git;
mod hidden_text;
mod login_item;
pub mod redirect;
mod temporary;
pub mod unreadable;

use crate::{Warning, entry::Entry, runs::Run, shell::Pipeline};
use std::path::Path;

/// What a rule gets to see of one entry.
pub struct Seen<'a> {
    pub entry: &'a Entry,
    pub commands: &'a [Pipeline],
    pub runs: &'a [Run],
    pub home: &'a Path,
    /// How far the project reaches: its repository, or its folder.
    pub within: &'a Path,
}

type Rule = fn(&Seen) -> Option<&'static str>;

const RULES: &[(&str, Rule)] = &[
    ("fetch-and-run", fetch_run::look),
    ("hidden-text", hidden_text::look),
    ("crossed-folders", crossed::look),
    ("disguised-script", disguised::look),
    ("temporary-origin", temporary::look),
    ("git-in-repository", git::look),
    ("redirect", redirect::look),
    ("odd-login-item", login_item::look),
];

pub fn all(seen: &Seen) -> impl Iterator<Item = Warning> {
    RULES.iter().filter_map(|(rule, look)| look(seen).map(|reason| Warning { rule, reason: reason.into() }))
}

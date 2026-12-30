//! What was typed into shells and other prompts. Only tokens and keys of a known form are told, since a name in a
//! command says little.

use super::{
    Place,
    tool::{Tool, by_form_only},
};

pub const HISTORY: Tool = Tool::new(
    "history",
    "Command history",
    &[
        Place::File(".zsh_history"),
        Place::File(".bash_history"),
        Place::File(".local/share/fish/fish_history"),
        Place::FilesIn(".zsh_sessions"),
        Place::File(".psql_history"),
        Place::File(".mysql_history"),
        Place::File(".rediscli_history"),
        Place::File(".python_history"),
        Place::File(".node_repl_history"),
    ],
    by_form_only,
    &[],
    "Where the secret was issued, make a new one and revoke the old one.",
)
.large()
.removing(
    "Delete every line of the history that holds it. From now on zsh can pass over commands that start with a space: add this to ~/.zshrc, and start such commands with a space.",
    "setopt HIST_IGNORE_SPACE",
);

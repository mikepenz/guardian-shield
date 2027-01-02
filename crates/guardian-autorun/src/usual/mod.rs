//! What many projects have. Saying so makes a list quicker to read. It never takes a warning away.

mod credentials;
mod fsmonitor;
mod git_lfs;
mod hooks_folder;
pub mod own;
mod ssh_identity;

use crate::{entry::Scope, warnings::Seen};

type Known = fn(&Seen) -> Option<&'static str>;

const ALL: &[Known] = &[credentials::look, fsmonitor::look, git_lfs::look, hooks_folder::look, ssh_identity::look];

pub fn of(seen: &Seen) -> Option<&'static str> {
    (seen.entry.scope != Scope::Embedded).then(|| ALL.iter().find_map(|known| known(seen)))?
}

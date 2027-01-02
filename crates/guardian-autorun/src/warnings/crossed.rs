//! An agent runs a script that lies in an editor's folder, or the other way round. A worm that spread through packages
//! left its files like this, so that each tool starts what is hidden with the other.

use super::Seen;
use crate::entry::Family;

pub fn look(seen: &Seen) -> Option<&'static str> {
    let own = seen.entry.family().filter(|_| seen.entry.source != "git")?;
    let runs = seen
        .commands
        .iter()
        .flatten()
        .filter_map(crate::shell::call)
        .flat_map(|call| std::iter::once(call.program).chain(call.scripts).filter(|word| word.contains('/')).collect::<Vec<_>>());
    let found = runs.filter_map(|word| Family::of(word.as_ref())).chain(
        // Also what a script of `package.json` runs.
        seen.runs.iter().filter(|r| r.run).filter_map(|r| Family::of(r.named.as_ref())),
    );
    found.into_iter().any(|other| other != own).then_some(match own {
        Family::Editor => "A task of an editor runs a file from a coding agent's folder.",
        Family::Agent => "A setting of a coding agent runs a file from an editor's folder.",
    })
}

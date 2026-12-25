//! The kinds of packages that the app names: those that this Mac has to do with.

use guardian_core::Store;
use guardian_proxy::Error;
use guardian_registry::{ALL, Ecosystem};

pub fn shown(store: &Store) -> Result<Vec<&'static dyn Ecosystem>, Error> {
    let mut all = Vec::new();
    for e in ALL {
        if store.seen(e.id())? {
            all.push(*e);
        }
    }
    // What never passes through us says nothing about what is downloaded on this Mac.
    if !all.iter().any(|e| e.passes_through()) {
        all.extend(ALL.iter().filter(|e| e.shown_at_first()));
    }
    Ok(all)
}

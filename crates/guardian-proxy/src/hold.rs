//! Waits for a person before a download is refused. The engine then checks it once more from the start, so nothing
//! comes through that the rules would not let through at that moment.

use crate::now;
use guardian_core::{Date, Reason, Store, Verdict, hold::Hold};
use guardian_registry::Ecosystem;
use std::time::Duration;

/// How often it is looked at whether a person decided.
const STEP: Duration = Duration::from_millis(500);

/// A request that is to wait, and what for.
pub(crate) struct Waits {
    pub hold: Hold,
    pub version: String,
    pub reason: Reason,
}

/// Returns once a person decided or the time is up.
pub(crate) async fn wait(store: &Store, eco: &dyn Ecosystem, package: &str, waits: &Waits) {
    // What the person is told about is written in the background.
    tokio::task::block_in_place(|| store.flush());
    while now() < waits.hold.until {
        tokio::time::sleep(STEP).await;
        if tokio::task::block_in_place(|| allowed(store, eco, package, waits)) {
            store.holds().end(eco.id(), package, &waits.version);
            return;
        }
        // "Keep waiting", or the list was cleared.
        if !store.still_asks(eco.id(), package, &waits.version).unwrap_or(false) {
            return;
        }
    }
}

/// Whether what held it back no longer does. Something worse that turned up also ends the wait; the check that follows
/// then refuses it.
fn allowed(store: &Store, eco: &dyn Ecosystem, package: &str, waits: &Waits) -> bool {
    let (policy, version) = (store.policy(), &waits.version);
    if matches!(waits.reason, Reason::Unsigned) {
        return policy.off || !policy.needs_signature(eco.id(), package, version, now());
    }
    let date = if let Reason::TooNew { published, .. } = waits.reason { Date::At(published) } else { Date::Unknown };
    let advisories = store.advisories(eco, package).unwrap_or_default();
    !matches!(policy.evaluate(eco, package, version, date, &advisories, now()), Verdict::Block(Reason::TooNew { .. } | Reason::UnknownDate))
}

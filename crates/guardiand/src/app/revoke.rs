//! What a person, or an agent, is told before a token is revoked while malware may be on this Mac. Some malware watches
//! the token it stole and destroys files as soon as the token stops working, so the order matters.

use guardian_core::{DAY, Store};
use guardian_proxy::Error;

/// How long after a report of malware the warning stays, also once the package is gone. What it left behind stays.
const KEPT: i64 = 30 * DAY;

const WARNING: &str = "Don’t revoke any token or sign out anywhere until the malware is removed. Some of it destroys files as soon as a stolen token stops working.";

/// The warning, while malware that was downloaded or locked here matters. `present` says that a project still has one.
pub fn warning(store: &Store, present: bool, now: i64) -> Result<Option<&'static str>, Error> {
    let lately = || store.query("SELECT 1 FROM alert WHERE malware != 0 AND at > ?1 LIMIT 1", [now - KEPT], |_| Ok(()));
    Ok((present || !lately()?.is_empty()).then_some(WARNING))
}

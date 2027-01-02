//! What a person, or an agent, is told while malware may be on this Mac. Revoking a stolen token is right. But some
//! malware watches the token and runs a destructive command once it is revoked, so people should know that first.

use guardian_core::{DAY, Store};
use guardian_proxy::Error;

/// How long after a report of malware the warning stays, also once the package is gone. What it left behind stays.
const KEPT: i64 = 30 * DAY;

const WARNING: &str = "Revoke tokens that may have been stolen. If you can, remove the malware first: some malware watches a stolen token and runs a destructive command once it is revoked.";

/// The warning, while malware that was downloaded or locked here matters. `present` says that a project still has one.
/// An incident that nobody has closed yet matters too.
pub fn warning(store: &Store, present: bool, now: i64) -> Result<Option<&'static str>, Error> {
    let lately = || store.query("SELECT 1 FROM alert WHERE malware != 0 AND at > ?1 LIMIT 1", [now - KEPT], |_| Ok(()));
    Ok((present || store.incident()?.is_some() || !lately()?.is_empty()).then_some(WARNING))
}

#[cfg(test)]
mod tests {
    /// `guardian hit` says it also when the service cannot be asked.
    #[test]
    fn the_warning_is_the_same_everywhere() {
        assert_eq!(super::WARNING, guardian_sweep::REVOKE_WARNING);
    }
}

//! Checks from outside whether registry connections really arrive here. The extension can be off, or go quiet after sleep.

use guardian_core::Store;
use guardian_proxy::now;
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};

/// `on` or `off`, and since when. Absent until the first clear answer.
pub const STATE: &str = "protection";
const EVERY: Duration = Duration::from_secs(300);

pub struct Health {
    pub store: Arc<Store>,
    pub certificate: PathBuf,
}

impl Health {
    /// Connects like any other program and looks for the answer that only we give. The certificate alone would prove
    /// nothing: the curl of macOS also accepts the real one of the registry, whatever it is told.
    /// `None` when the network is not there.
    pub async fn check(&self) -> Option<bool> {
        let mut curl = tokio::process::Command::new("/usr/bin/curl");
        curl.args(["-q", "--silent", "--noproxy", "*", "--max-time", "5", "--max-filesize", "10000", "--cacert"]).arg(&self.certificate);
        curl.arg(format!("https://registry.npmjs.org{}", guardian_proxy::engine::HEALTH)).stdin(Stdio::null());
        let out = curl.output().await.ok()?;
        let on = verdict(out.status.code()?, &out.stdout)?;
        let state = if on { "on" } else { "off" };
        let before = self.store.state(STATE).ok().flatten();
        if before.as_deref().and_then(|b| b.split(' ').next()) != Some(state) {
            guardian_log::info!("protection is {state}");
            let _ = self.store.audit("protection", &format!("downloads are {}", if on { "checked" } else { "not checked" }));
            let _ = self.store.set_state(STATE, &format!("{state} {}", now()));
        }
        Some(on)
    }

    pub async fn run(self: Arc<Self>) {
        loop {
            self.check().await;
            if let Err(e) = tokio::task::block_in_place(|| self.store.check_rules()) {
                guardian_log::warn!("the rules could not be checked: {e}");
            }
            tokio::time::sleep(EVERY).await;
        }
    }
}

fn verdict(code: i32, answer: &[u8]) -> Option<bool> {
    match code {
        0 => Some(answer == guardian_proxy::engine::HEALTHY.as_bytes()),
        // A certificate that is neither ours nor known, or a longer answer than ours.
        60 | 63 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_answer_counts() {
        assert_eq!(verdict(0, b"Guardian Shield"), Some(true));
        assert_eq!(verdict(0, b"{\"error\":\"Not found\"}"), Some(false));
        assert_eq!(verdict(60, b""), Some(false));
        assert_eq!(verdict(6, b""), None, "offline");
    }
}

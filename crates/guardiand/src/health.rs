//! Checks from outside whether registry connections really arrive here. The extension can be off, or go quiet after sleep.

use guardian_core::Store;
use guardian_proxy::now;
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::sync::watch;

/// `on` or `off`, and since when. Absent until the first clear answer.
pub const STATE: &str = "protection";
const EVERY: Duration = Duration::from_secs(300);

/// macOS starts an extension that ended again. Only if that takes longer, something is wrong.
const GRACE: Duration = Duration::from_secs(5);

pub struct Health {
    pub store: Arc<Store>,
    pub certificate: PathBuf,
    /// How many connections the extension holds open to hear about changes. None while it is not there.
    pub extensions: watch::Sender<usize>,
}

/// The extension is there as long as this is kept.
pub struct Present<'a>(&'a Health);
impl Drop for Present<'_> {
    fn drop(&mut self) {
        self.0.extensions.send_modify(|n| *n -= 1);
    }
}

impl Health {
    pub fn new(store: Arc<Store>, certificate: PathBuf) -> Self {
        Self { store, certificate, extensions: watch::channel(0).0 }
    }
    pub fn present(&self) -> Present<'_> {
        self.extensions.send_modify(|n| *n += 1);
        Present(self)
    }

    /// Looks at once when the extension goes or comes back, instead of minutes later.
    pub async fn follow_extension(self: Arc<Self>) {
        let mut extensions = self.extensions.subscribe();
        loop {
            // The first one tells nothing new: the service has just started and looks anyway.
            if extensions.wait_for(|n| *n > 0).await.is_err() {
                return;
            }
            loop {
                let _ = extensions.wait_for(|n| *n == 0).await;
                if tokio::time::timeout(GRACE, extensions.wait_for(|n| *n > 0)).await.is_err() {
                    break;
                }
                guardian_log::warn!("the network extension ended and came back");
            }
            guardian_log::warn!("the network extension is gone");
            // Without a network there is no answer yet.
            while *extensions.borrow_and_update() == 0 && self.check().await.is_none() {
                let _ = tokio::time::timeout(GRACE, extensions.changed()).await;
            }
            let _ = extensions.wait_for(|n| *n > 0).await;
            // The rules of macOS take a moment to count.
            tokio::time::sleep(Duration::from_secs(1)).await;
            self.check().await;
        }
    }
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
            if let Err(e) = tokio::task::block_in_place(|| self.store.drop_outgrown(now())) {
                guardian_log::warn!("approvals that are not needed any more could not be removed: {e}");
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
    fn the_extension_counts_as_there_while_it_is_connected() {
        let dir = tempfile::tempdir().unwrap();
        let health = Health::new(Arc::new(Store::open(&dir.path().join("t.db")).unwrap()), PathBuf::new());
        let (a, b) = (health.present(), health.present());
        assert_eq!(*health.extensions.borrow(), 2);
        drop(a);
        assert_eq!(*health.extensions.borrow(), 1);
        drop(b);
        assert_eq!(*health.extensions.borrow(), 0);
    }

    #[test]
    fn only_our_own_answer_counts() {
        assert_eq!(verdict(0, b"Guardian Shield"), Some(true));
        assert_eq!(verdict(0, b"{\"error\":\"Not found\"}"), Some(false));
        assert_eq!(verdict(60, b""), Some(false));
        assert_eq!(verdict(6, b""), None, "offline");
    }
}

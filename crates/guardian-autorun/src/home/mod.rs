//! What of the person and of the Mac runs by itself, besides what projects bring. Each kind is a module of its own.

pub mod agents;
pub mod cron;
pub mod launch;
pub mod plist;
pub mod shell_profiles;

use std::path::PathBuf;

/// What of this Mac is looked at. Whoever asks says where it is, so that a test can look at a made-up one.
#[derive(Debug, Default)]
pub struct Machine {
    pub home: PathBuf,
    /// Folders of launch items besides `~/Library/LaunchAgents`.
    pub launch: Vec<PathBuf>,
    /// What `crontab -l` says.
    pub crontab: Option<String>,
    /// Lines that Guardian Shield itself writes into settings of Git.
    pub own: Vec<String>,
}

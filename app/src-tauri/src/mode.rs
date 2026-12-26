//! How downloads are checked: with a certificate that macOS trusts, or by a server on this Mac that tools are told to ask
//! (`docs/mirror-mode.md`). The switch is the one of `guardian service mode`, run for an administrator in the way the
//! app does everything that needs root, and then the settings of the person's tools follow.

use crate::{Result, as_admin, home, session, shell, trust_no_other};
use guardian_setup::{
    FOLDER, State, check, connect, leave,
    service::{self, Served, WITH_CERTIFICATE, WITHOUT_CERTIFICATE, WITHOUT_HTTPS},
};
use serde_json::{Value, json};
use std::{
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// What the person chose between. The words are the ones of `guardian service mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// macOS trusts a certificate of ours, and the network extension hands registry connections to the service.
    Certificate,
    /// Tools ask a server on this Mac over HTTPS, with a certificate that only they are told about.
    Local,
    /// The same without any encryption.
    LocalPlain,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Certificate, Self::Local, Self::LocalPlain];

    pub fn id(self) -> &'static str {
        match self {
            Self::Certificate => "certificate",
            Self::Local => "local",
            Self::LocalPlain => "local-plain",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == word)
    }

    /// Only what the description of the service says counts.
    pub fn of(served: Option<Served>) -> Self {
        match served {
            None => Self::Certificate,
            Some(Served { tls: true, .. }) => Self::Local,
            Some(Served { tls: false, .. }) => Self::LocalPlain,
        }
    }

    /// What `guardian service mode` says that it will do.
    fn steps(self) -> &'static [&'static str] {
        match self {
            Self::Certificate => WITH_CERTIFICATE,
            Self::Local | Self::LocalPlain => WITHOUT_CERTIFICATE,
        }
    }

    /// What the app does besides, for the person's own tools.
    fn app_steps(self) -> &'static [&'static str] {
        match self {
            Self::Certificate => &["change the settings of your tools, so they accept the certificate again"],
            Self::Local => &["change the settings of your tools, so they ask the server and trust its certificate"],
            Self::LocalPlain => &["change the settings of your tools, so they ask the server"],
        }
    }

    /// Something that has to be said before, and then agreed to in words.
    fn warning(self) -> Option<&'static str> {
        (self == Self::LocalPlain).then_some(WITHOUT_HTTPS)
    }

    /// What the program next to the app is asked, which is what a person would type after `guardian`.
    fn command(self) -> &'static str {
        match self {
            Self::Certificate => "service mode certificate",
            Self::Local => "service mode local",
            Self::LocalPlain => "service mode local-plain",
        }
    }

    /// What macOS says in its window. Without any quotes, since it stands in a script.
    fn prompt(self) -> &'static str {
        match self {
            Self::Certificate => "Guardian Shield lets macOS trust its certificate again.",
            Self::Local | Self::LocalPlain => "Guardian Shield starts a server on this Mac and stops macOS from trusting its certificate.",
        }
    }

    /// What the switch from `from` will do and what has to be said first, for the sheet that asks.
    pub fn plan(self, from: Self) -> Value {
        let steps: Vec<_> = self.steps_from(from).iter().chain(self.app_steps()).collect();
        json!({ "mode": self.id(), "steps": steps, "warning": self.warning() })
    }

    /// Between the two ways of serving, the server stays where it is and only changes how it answers.
    fn steps_from(self, from: Self) -> &'static [&'static str] {
        match (from, self) {
            (Self::Local, Self::LocalPlain) => &["serve without encryption, on the same port"],
            (Self::LocalPlain, Self::Local) => {
                &["serve with https again, on the same port, with a certificate that only your tools are told about"]
            }
            _ => self.steps(),
        }
    }
}

/// What a person's settings need after a switch from `before` to `now`: for the server on this Mac, only what is about it;
/// for the certificate, everything that was taken back for it, and what was set for the server goes.
fn follow(home: &Path, shell: &str, folder: &Path, before: Option<Served>, now: Option<Served>) -> io::Result<()> {
    if now.is_none() {
        // Done for everyone by the program that runs as an administrator already. This only makes sure of the person.
        leave(home, before)?;
        return connect(home, shell, folder, None, None);
    }
    for tool in check(home, shell, folder, now)?.iter().filter(|t| t.server && t.state != State::Ready) {
        connect(home, shell, folder, now, Some(tool.name))?;
    }
    Ok(())
}

/// Only one switch at a time. The window of macOS stays up until a person answers, and a second press must not open another.
static SWITCHING: AtomicBool = AtomicBool::new(false);

struct Switching;

impl Switching {
    fn begin() -> Result<Self> {
        SWITCHING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).map(|_| Self).map_err(|_| "Already switching.".into())
    }
}

impl Drop for Switching {
    fn drop(&mut self) {
        SWITCHING.store(false, Ordering::Release);
    }
}

/// What the person has to read before they agree. Changes nothing.
#[tauri::command]
pub fn mode_plan(to: String) -> Result<Value> {
    let from = Mode::of(service::served());
    Mode::parse(&to).map(|to| to.plan(from)).ok_or_else(|| "unknown mode".into())
}

/// Switches how downloads are checked. macOS asks for an administrator first. `understood` is for what has to be said first,
/// and the window only sends it after the person agreed in words.
#[tauri::command]
pub async fn mode_switch(to: String, understood: bool) -> Result<()> {
    let to = Mode::parse(&to).ok_or("unknown mode")?;
    let before = service::served();
    if Mode::of(before) == to {
        return Err("Downloads are checked this way already.".into());
    }
    if !service::is_installed() {
        return Err("Install the background service first.".into());
    }
    if to.warning().is_some() && !understood {
        return Err("Say that you understand the warning first.".into());
    }
    let _only = Switching::begin()?;
    let done = switch(to, before).await;
    match &done {
        Ok(()) => guardian_log::info!(mode = to.id(), "the way downloads are checked was switched"),
        Err(e) => guardian_log::error!(mode = to.id(), "the way downloads are checked was not switched: {e}"),
    }
    done
}

async fn switch(to: Mode, before: Option<Served>) -> Result<()> {
    as_admin(to.command(), to.prompt()).await?;
    let now = service::served();
    // The program that ran as an administrator may have stopped halfway, or been another version that does not know it.
    if Mode::of(now) != to {
        return Err("The mode did not change. Update the background service, then try again.".into());
    }
    let (home, shell) = (home()?, shell());
    let moved = tauri::async_runtime::spawn_blocking(move || follow(&home, &shell, Path::new(FOLDER), before, now))
        .await
        .map_err(|e| e.to_string())?;
    if now.is_none() {
        trust_no_other().await;
    }
    session();
    moved.map_err(|e| format!("Switched, but your tools were not all changed: {e}. Look at Your tools under Manage."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TLS: Served = Served { tls: true, port: 23456 };
    const PLAIN: Served = Served { tls: false, port: 23456 };

    #[test]
    fn the_mode_is_told_by_what_the_service_serves() {
        assert_eq!([None, Some(TLS), Some(PLAIN)].map(Mode::of), Mode::ALL);
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.id()), Some(m), "{m:?}");
        }
        assert_eq!(Mode::parse("local-plane"), None);
    }

    #[test]
    fn every_mode_is_switched_with_the_words_of_the_command_line() {
        for m in Mode::ALL {
            assert_eq!(m.command(), format!("service mode {}", m.id()));
            assert!(!m.prompt().contains(['"', '\\', '\'']), "it stands in a script: {}", m.prompt());
        }
    }

    #[test]
    fn only_the_mode_without_encryption_has_to_be_warned_about() {
        assert_eq!(Mode::LocalPlain.plan(Mode::Certificate)["warning"], WITHOUT_HTTPS);
        assert_eq!(Mode::LocalPlain.plan(Mode::Local)["warning"], WITHOUT_HTTPS);
        assert!(Mode::Local.plan(Mode::Certificate)["warning"].is_null() && Mode::Certificate.plan(Mode::Local)["warning"].is_null());
        for to in Mode::ALL {
            for from in Mode::ALL.into_iter().filter(|f| *f != to) {
                let steps = to.plan(from)["steps"].as_array().unwrap().len();
                assert_eq!(
                    steps,
                    to.steps_from(from).len() + to.app_steps().len(),
                    "{from:?} to {to:?} says what it does, the program's and ours"
                );
                assert!(steps >= 2);
            }
        }
    }

    #[test]
    fn a_change_between_the_two_ways_of_serving_does_not_say_that_the_server_starts() {
        for (from, to) in [(Mode::Local, Mode::LocalPlain), (Mode::LocalPlain, Mode::Local)] {
            assert!(to.plan(from)["steps"][0].as_str().unwrap().contains("same port"));
        }
        assert!(Mode::Local.plan(Mode::Certificate)["steps"][0].as_str().unwrap().contains("start a server"));
    }

    fn person() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".npm")).unwrap();
        home
    }

    #[test]
    fn tools_follow_the_server_and_come_back_to_the_certificate() {
        let (home, folder) = (person(), Path::new("/Library/GuardianShield"));
        let npmrc = home.path().join(".npmrc");
        let lines = || fs::read_to_string(&npmrc).unwrap_or_default();
        follow(home.path(), "/bin/zsh", folder, None, Some(TLS)).unwrap();
        assert!(lines().contains("registry=https://127.0.0.1:23456/") && lines().contains("cafile="), "{}", lines());
        // The same port, with the certificate that only the tools know about no longer there.
        follow(home.path(), "/bin/zsh", folder, Some(TLS), Some(PLAIN)).unwrap();
        assert!(lines().contains("registry=http://127.0.0.1:23456/") && !lines().contains("cafile="), "{}", lines());
        follow(home.path(), "/bin/zsh", folder, Some(PLAIN), None).unwrap();
        assert!(!lines().contains("127.0.0.1"), "nothing points at a port that anybody can take: {}", lines());
    }

    #[test]
    fn what_the_person_wrote_themselves_stays_when_tools_follow() {
        let (home, folder) = (person(), Path::new("/Library/GuardianShield"));
        let npmrc = home.path().join(".npmrc");
        fs::write(&npmrc, "//registry.example.com/:_authToken=abc\n").unwrap();
        follow(home.path(), "/bin/zsh", folder, None, Some(TLS)).unwrap();
        follow(home.path(), "/bin/zsh", folder, Some(TLS), None).unwrap();
        assert_eq!(fs::read_to_string(&npmrc).unwrap(), "//registry.example.com/:_authToken=abc\n");
    }

    #[test]
    fn a_second_switch_waits_for_the_first() {
        let first = Switching::begin().unwrap();
        assert!(Switching::begin().is_err());
        drop(first);
        assert!(Switching::begin().is_ok());
    }
}

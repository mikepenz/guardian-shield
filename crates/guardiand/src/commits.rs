//! The service's part of the check before commits. It keeps what was stopped and what a person let through, and writes
//! the latter where the check can read it and no program of a person can write.

use guardian_core::{Store, store::Stopped};
use guardian_proxy::Error;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write as _,
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
};

/// Writes the fingerprints of what may pass, and whether versions have to be pinned. Administrators can read the file, like the sockets.
pub fn publish(store: &Store) -> Result<(), Error> {
    let allowed: Vec<String> = store.let_through_all()?.into_iter().map(|p| p.id).collect();
    let text = json!({ "salt": store.commit_salt()?, "allowed": allowed, "pinned": store.requires_pinned()? }).to_string();
    let file = store.path().with_file_name(guardian_setup::COMMITS);
    let temp = file.with_extension("new");
    let _ = fs::remove_file(&temp);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?.write_all(text.as_bytes())?;
    // SAFETY: this call has no conditions.
    if unsafe { libc::geteuid() } == 0 {
        std::os::unix::fs::chown(&temp, None, Some(crate::ADMIN))?;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o640))?;
    }
    Ok(fs::rename(temp, file)?)
}

/// For the app.
pub fn list(store: &Store, now: i64) -> Result<Value, Error> {
    Ok(json!({ "now": now, "stopped": store.stopped(now)?, "allowed": store.let_through_all()?, "pinned": store.requires_pinned()? }))
}

/// Text that came from any program: one line of limited length.
fn line(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(most).collect()
}

fn is_fingerprint(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The check tells what it stopped. Any program could send this, so it only fills a list that a person looks at.
pub fn stopped(store: &Store, repository: &str, findings: Vec<Stopped>, now: i64) -> Result<(), Error> {
    let kept: Vec<Stopped> = findings
        .into_iter()
        .filter(|s| is_fingerprint(&s.id) && is_fingerprint(&s.anywhere))
        .take(20)
        .map(|s| Stopped {
            repository: line(repository, 400),
            file: line(&s.file, 400),
            kind: line(&s.kind, 60),
            hint: line(&s.hint, 48),
            note: String::new(),
            ..s
        })
        .collect();
    Ok(store.note_stopped(&kept, now)?)
}

/// An agent says why something may pass. It does not let it through.
pub fn ask(store: &Store, id: &str, reason: &str) -> Result<(), Error> {
    if id.len() < 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Give the code that the check showed.".into());
    }
    let reason = line(reason, 200);
    if reason.trim().is_empty() || !store.ask_stopped(id, reason.trim())? {
        return Err("Nothing that was stopped has this code.".into());
    }
    Ok(())
}

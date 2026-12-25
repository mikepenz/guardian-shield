//! Takes Guardian Shield off this Mac. Until the administrator agrees, everything can be put back, and is, if the person
//! cancels. After that nothing stops halfway: what macOS does not let go of is told at the end.

use crate::{
    Result, as_admin, bridge, container, home, install_container, session, setup_apply, setup_undo, switch, tools, write_commit_check,
};
use guardian_setup::{State, git_hook, service, skill::Skill};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// The service is gone because the person wanted it, so nobody has to be told.
pub static GONE: AtomicBool = AtomicBool::new(false);

const ID: &str = "com.mikepenz.guardianshield";

/// What this app and macOS keep about it in the home folder.
fn traces(home: &Path) -> Vec<PathBuf> {
    let library = home.join("Library");
    let mut all: Vec<_> = ["Application Support", "Caches", "WebKit", "HTTPStorages"].iter().map(|f| library.join(f).join(ID)).collect();
    all.extend([
        library.join("Logs/Guardian Shield"),
        library.join(format!("Preferences/{ID}.plist")),
        library.join(format!("Saved Application State/{ID}.savedState")),
    ]);
    all
}

/// A link is removed itself, never what it leads to.
fn delete(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Everything but the app and its own files. Says what is left for the person to do.
#[tauri::command]
pub async fn uninstall() -> Result<Value> {
    let was_on = bridge::call("extension", "").await.is_ok_and(|s| s == "on");
    let connected = tools()?.iter().any(|t| t.state == State::Ready);
    let stands_in = container()? == Some(true);
    let hooked = match git_hook::state(&git_hook::Places::of(&home()?), Path::new(guardian_setup::FOLDER)) {
        git_hook::State::On { extras, .. } => Some(extras),
        _ => None,
    };
    // Asks the person. While the extension runs without the service, no registry can be reached at all.
    switch(false).await?;
    GONE.store(true, Ordering::Release);
    let removed = match write_commit_check(None).and_then(|()| setup_undo()) {
        Ok(()) if service::is_installed() => {
            as_admin("service remove without-person", "Guardian Shield removes its background service, with its history and settings.")
                .await
        }
        done => done,
    };
    if let Err(e) = removed {
        GONE.store(false, Ordering::Release);
        guardian_log::warn!("not removed: {e}");
        // Back to how it was, as far as the service is still there.
        if service::is_running() {
            if connected && let Err(e) = setup_apply(None) {
                guardian_log::error!("the tools could not be connected again: {e}");
            }
            if hooked.is_some()
                && let Err(e) = write_commit_check(hooked)
            {
                guardian_log::error!("the check before commits could not be turned on again: {e}");
            }
            if stands_in && let Err(e) = install_container() {
                guardian_log::error!("the container command could not be installed again: {e}");
            }
            if was_on && let Err(e) = switch(true).await {
                guardian_log::error!("protection could not be turned on again: {e}");
                return Err("not-removed-off".into());
            }
        }
        return Err(e);
    }
    session();
    let mut left = Vec::new();
    let done =
        tauri::async_runtime::spawn_blocking(|| service::trust_only(&[]).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?;
    note(&mut left, "certificate", done);
    note(&mut left, "extension", bridge::call("remove-extension", "").await.map(drop));
    note(&mut left, "login", bridge::call("login", "off").await.map(drop));
    note(&mut left, "skill", Skill::new(&home()?).remove().map(drop).map_err(|e| e.to_string()));
    Ok(json!({ "left": left }))
}

fn note(left: &mut Vec<&'static str>, what: &'static str, done: Result<()>) {
    if let Err(e) = done {
        guardian_log::warn!(what, "still there: {e}");
        left.push(what);
    }
}

/// The last step: our files in the home folder, the app itself, and the end of it.
#[tauri::command]
pub async fn leave(app: tauri::AppHandle) -> Result<()> {
    if !GONE.load(Ordering::Acquire) {
        return Err("Guardian Shield is still installed".into());
    }
    bridge::call("trash-app", "").await?;
    for path in traces(&home()?) {
        let _ = delete(&path);
    }
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_files_go() {
        let home = tempfile::tempdir().unwrap();
        let other = home.path().join("Library/Caches/com.example.other");
        let elsewhere = home.path().join("elsewhere");
        for folder in [&other, &elsewhere, &home.path().join("Library/Logs")] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(elsewhere.join("mine"), "").unwrap();
        let all = traces(home.path());
        for (i, path) in all.iter().enumerate() {
            assert!(path.starts_with(home.path().join("Library")) && path.to_string_lossy().contains("uardian"), "{path:?}");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            match i {
                0 => std::os::unix::fs::symlink(&elsewhere, path).unwrap(),
                1 => fs::write(path, "").unwrap(),
                _ => fs::create_dir_all(path.join("deep")).unwrap(),
            }
        }
        for _ in 0..2 {
            all.iter().for_each(|p| delete(p).unwrap());
        }
        assert!(all.iter().all(|p| fs::symlink_metadata(p).is_err()));
        assert!(other.exists() && elsewhere.join("mine").exists());
    }
}

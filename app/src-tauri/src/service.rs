//! Talks to the background service, and decides what a person has to confirm first.

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

fn connect() -> Result<UnixStream> {
    #[cfg(feature = "other-folder")]
    let folder = std::env::var("GUARDIAN_FOLDER").unwrap_or_else(|_| guardian_setup::FOLDER.into());
    #[cfg(not(feature = "other-folder"))]
    let folder = guardian_setup::FOLDER;
    UnixStream::connect(format!("{folder}/app.sock")).map_err(|_| "not-running".into())
}

/// Blocks until the service has answered.
fn send(command: &Value) -> Result<Value> {
    let run = || -> std::io::Result<Value> {
        let mut stream = connect().map_err(std::io::Error::other)?;
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        stream.write_all(format!("{command}\n").as_bytes())?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    let answer = run().map_err(|_| "not-running".to_owned())?;
    match answer["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(answer),
    }
}

/// Never asks the person. Only for commands from our own Rust code that need no confirmation.
pub async fn ask(command: Value) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || send(&command)).await.map_err(|e| e.to_string())?
}

/// Whether a setting only gets stricter than it is now, or has nothing to do with protection.
fn stricter(c: &Value, now: &Value) -> bool {
    let key = c["key"].as_str().unwrap_or_default();
    let Some(new) = c["value"].as_i64() else { return false };
    match key {
        // Malware found later is noticed however long deleted projects are kept.
        "detailed_log" | "keep_deleted" => true,
        // The service tells the wait in days, and takes it in seconds.
        "min_age" => now["min_age"].as_i64().is_some_and(|days| new >= days * 86_400),
        "block_critical" => new != 0,
        "advisory_interval" => now["interval"].as_i64().is_some_and(|i| new <= i),
        _ => false,
    }
}

/// What macOS shows after "Guardian Shield is trying to", or nothing if the command loosens nothing.
/// `now` is how the settings are at the moment.
fn confirmation(c: &Value, now: &Value) -> Option<String> {
    let text = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
    match c["command"].as_str().unwrap_or_default() {
        "watch" | "overview" | "notices" | "packages" | "projects" | "statistics" | "settings" | "history" | "details" | "advisories" | "mirrors" | "posture" => None,
        // Names and lists allow nothing.
        "name-project" | "import" | "imported" => None,
        // Hides a report in the lists. What may be downloaded stays the same, and malware cannot be hidden.
        "not-relevant" => None,
        "keep-waiting" | "resume" | "revoke" | "untrust" => None,
        "protection" if c["on"] == true => None,
        "protection" => Some("turn off all protection, so packages download unchecked".into()),
        "allow" => Some(format!("allow {} {}", text("package"), text("version"))),
        "allow-all" => Some(format!("allow new versions without waiting for {} minutes", c["minutes"])),
        "trust" => Some(format!("always trust new versions of {}", text("pattern"))),
        // Decides where packages come from, and going back can bring in a stranger's package with the name of a private one.
        "set-mirror" => Some(match c["url"].as_str() {
            Some(url) => format!("fetch packages from {url} instead of {}", text("registry")),
            None => format!("fetch packages from {} again, without the mirror", text("registry")),
        }),
        "set" if stricter(c, now) => None,
        // Anything new asks, until someone decides that it need not.
        _ => Some("change how packages are checked".into()),
    }
}

/// For everything that comes from a window or a notification.
pub async fn act(mut command: Value) -> Result<Value> {
    // The service writes this into its history, so no window may set it.
    command.as_object_mut().map(|c| c.remove("confirmed"));
    let now = if command["command"] == "set" { ask(json!({ "command": "settings" })).await? } else { Value::Null };
    if let Some(reason) = confirmation(&command, &now) {
        command["confirmed"] = confirm(&reason).await.inspect_err(|e| guardian_log::info!(reason, "not confirmed: {e}"))?.into();
    }
    ask(command).await.inspect_err(|e| guardian_log::warn!("the service answered: {e}"))
}

const EITHER: &str = "a fingerprint or the password";
const FINGERPRINT: &str = "a fingerprint";

/// Asks the person at the Mac, in the way they chose.
async fn confirm(reason: &str) -> Result<&'static str> {
    // Without the service, protection can only be switched off to reach the registries again. That must stay possible.
    let wanted = match ask(json!({ "command": "settings" })).await {
        Ok(s) => s["fingerprints"].as_str().map(str::to_owned),
        Err(e) if e == "not-running" => None,
        Err(e) => return Err(e),
    };
    let Some(wanted) = wanted else { return crate::bridge::call("confirm", reason).await.map(|_| EITHER) };
    known(&wanted, &crate::bridge::call("fingerprint", reason).await?).map(|()| FINGERPRINT)
}

/// A finger that was added later does not count, since the password is enough to add one.
fn known(wanted: &str, now: &str) -> Result<()> {
    if wanted == now { Ok(()) } else { Err("fingerprints-changed".into()) }
}

/// Switches between only a fingerprint, and a fingerprint or the password. The present way has to agree first.
pub async fn confirm_with(fingerprint: bool) -> Result<Value> {
    let (fingerprints, how) = if fingerprint {
        // Without a set to compare with, a changed finger could take the place of the known ones.
        if ask(json!({ "command": "settings" })).await?["fingerprints"].is_string() {
            return Ok(json!({ "ok": true }));
        }
        // Agrees to the change and shows that the sensor works, in one go.
        let now = crate::bridge::call("fingerprint", "accept only your fingerprint from now on").await?;
        if now.is_empty() {
            return Err("no-fingerprint".into());
        }
        (now.into(), FINGERPRINT)
    } else {
        (Value::Null, confirm("accept the password of this Mac as well").await?)
    };
    ask(json!({ "command": "confirm-with", "fingerprints": fingerprints, "confirmed": how })).await
}

/// Calls `f` after every change, and when the service comes or goes. Never returns.
pub fn watch(f: impl Fn(bool)) {
    let mut before = None;
    loop {
        if let Ok(mut stream) = connect()
            && stream.write_all(b"{\"command\":\"watch\"}\n").is_ok()
        {
            before = Some(true);
            f(true);
            for line in BufReader::new(stream).lines() {
                if line.is_err() {
                    break;
                }
                f(true);
            }
        }
        if before != Some(false) {
            before = Some(false);
            f(false);
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_added_later_does_not_count() {
        assert!(known("a", "a").is_ok());
        assert!(known("a", "b").is_err() && known("a", "").is_err());
    }

    #[test]
    fn everything_that_loosens_protection_needs_a_person() {
        let now = json!({ "min_age": 7, "block_critical": true, "interval": 3600 });
        for c in [
            json!({ "command": "allow", "package": "a", "version": "1" }),
            json!({ "command": "allow-all", "minutes": 15 }),
            json!({ "command": "trust", "pattern": "@a/*" }),
            json!({ "command": "protection", "on": false }),
            json!({ "command": "protection" }),
            json!({ "command": "set", "key": "min_age", "value": 6 * 86400 }),
            json!({ "command": "set", "key": "min_age", "value": 0 }),
            json!({ "command": "set", "key": "block_critical", "value": 0 }),
            json!({ "command": "set", "key": "advisory_interval", "value": 86400 }),
            json!({ "command": "set", "key": "something-new", "value": 1 }),
            json!({ "command": "confirm-with" }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": "https://nexus.example.com/npm", "login": { "kind": "keep" } }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": null, "login": { "kind": "none" } }),
            json!({ "command": "something-new" }),
            json!({}),
        ] {
            assert!(confirmation(&c, &now).is_some() && confirmation(&c, &Value::Null).is_some(), "{c}");
        }
        for c in [
            json!({ "command": "overview" }),
            json!({ "command": "mirrors" }),
            json!({ "command": "revoke", "id": 1 }),
            json!({ "command": "protection", "on": true }),
            json!({ "command": "name-project", "path": "/p", "name": "x" }),
            json!({ "command": "set", "key": "min_age", "value": 14 * 86400 }),
            json!({ "command": "set", "key": "block_critical", "value": 1 }),
            json!({ "command": "set", "key": "advisory_interval", "value": 3600 }),
            json!({ "command": "set", "key": "detailed_log", "value": 0 }),
        ] {
            assert!(confirmation(&c, &now).is_none(), "{c}");
        }
    }
}

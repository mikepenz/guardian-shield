//! Talks to the background service, and decides what a person has to confirm first.

use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{fs::FileTypeExt, net::UnixStream},
    },
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
/// Only this app gets an answer here.
const APP: &str = "app.sock";

fn connect(socket: &str) -> Result<UnixStream> {
    #[cfg(feature = "other-folder")]
    let folder = std::env::var("GUARDIAN_FOLDER").unwrap_or_else(|_| guardian_setup::FOLDER.into());
    #[cfg(not(feature = "other-folder"))]
    let folder = guardian_setup::FOLDER;
    UnixStream::connect(format!("{folder}/{socket}")).map_err(|_| "not-running".into())
}

/// Whether the service said nothing at first, because it is from before the word below. Then there is no long wait.
static SILENT: AtomicBool = AtomicBool::new(false);

/// Another program may have started us with a connection to the service as our output. The service would then take what
/// that program sends for ours as soon as we print something. Has to run before anything else.
pub fn drop_foreign_connections() {
    (0..3).for_each(drop_connection);
}

fn drop_connection(fd: RawFd) {
    unsafe extern "C" {
        fn dup2(from: RawFd, to: RawFd) -> RawFd;
    }
    // SAFETY: the file is only asked for its kind and never closed here.
    let file = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    if file.metadata().is_ok_and(|m| m.file_type().is_socket()) {
        let nothing = File::options().read(true).write(true).open("/dev/null");
        // SAFETY: both numbers are open, and the second now stands for nothing.
        let done = nothing.is_ok_and(|n| unsafe { dup2(n.as_raw_fd(), fd) } == fd);
        if !done {
            std::process::abort();
        }
    }
}

/// The service recognizes this app and then tells it a word, which has to come back with every command. So no other
/// program can send one over a connection of ours.
fn with_word(stream: &mut UnixStream, command: &Value) -> std::io::Result<Value> {
    let (mut line, mut byte, mut command) = (Vec::new(), [0], command.clone());
    stream.set_read_timeout(Some(Duration::from_millis(if SILENT.load(Ordering::Relaxed) { 50 } else { 2000 })))?;
    // Byte by byte, so nothing of a later answer is taken.
    while line.len() < 256 && stream.read(&mut byte).is_ok_and(|n| n == 1) && byte != *b"\n" {
        line.push(byte[0]);
    }
    let hello = serde_json::from_slice::<Value>(&line);
    SILENT.store(hello.is_err(), Ordering::Relaxed);
    if let Ok(hello) = hello {
        command["word"] = hello["word"].clone();
    }
    Ok(command)
}

/// Blocks until the service has answered.
fn send(command: &Value, socket: &str) -> Result<Value> {
    let run = || -> std::io::Result<Value> {
        let mut stream = connect(socket).map_err(std::io::Error::other)?;
        let command = if socket == APP { with_word(&mut stream, command)? } else { command.clone() };
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        stream.write_all(format!("{command}\n").as_bytes())?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    let mut answer = run().map_err(|_| "not-running".to_owned())?;
    // The service was updated, and its word came later than we waited. Without it, nothing was done yet.
    if socket == APP && answer["word"].is_string() {
        SILENT.store(false, Ordering::Relaxed);
        answer = run().map_err(|_| "not-running".to_owned())?;
    }
    match answer["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(answer),
    }
}

/// Never asks the person. Only for commands from our own Rust code that need no confirmation.
pub async fn ask(command: Value) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || send(&command, APP)).await.map_err(|e| e.to_string())?
}

/// The last lines of the service's log. The command line tool can ask for them too.
pub async fn logs(lines: usize) -> Result<String> {
    let answer = tauri::async_runtime::spawn_blocking(move || send(&json!({ "command": "logs", "lines": lines }), "control.sock")).await.map_err(|e| e.to_string())??;
    Ok(answer["lines"].as_str().unwrap_or_default().to_owned())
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
        "block_critical" | "require_https" | "signed" => new != 0,
        key if key.starts_with("signed:") || key.starts_with("wait:") => new != 0,
        "advisory_interval" => now["interval"].as_i64().is_some_and(|i| new <= i),
        _ => false,
    }
}

/// Whether every repository that is checked now stays checked. `now` is the list of them.
fn covers_more(c: &Value, now: &Value) -> bool {
    let (Some(ids), Some(all)) = (c["ids"].as_array(), now.as_array()) else { return false };
    all.iter().filter(|r| r["status"] == "checked").all(|r| ids.contains(&r["id"]))
}

/// What macOS shows after "Guardian Shield is trying to", or nothing if the command loosens nothing.
/// `now` is how the settings are at the moment.
fn confirmation(c: &Value, now: &Value) -> Option<String> {
    let text = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
    match c["command"].as_str().unwrap_or_default() {
        "watch" | "overview" | "notices" | "packages" | "projects" | "statistics" | "settings" | "history" | "details" | "advisories" | "mirrors" | "posture" | "repositories" => None,
        // Names and lists allow nothing.
        "name-project" | "import" | "imported" | "found-repositories" => None,
        // Only makes a certificate that nobody trusts yet.
        "prepare-repositories" => None,
        "cover-repositories" if covers_more(c, now) => None,
        "cover-repositories" => Some("stop checking a repository, so its packages download unchecked".into()),
        "allow-repository" if c["on"] == false => None,
        "allow-repository" => Some("use a repository without encryption, where anyone on the way can change packages".into()),
        "repository-waits" if c["on"] == true => None,
        "repository-waits" => Some("let new versions from a repository through without waiting".into()),
        // Hides a report in the lists. What may be downloaded stays the same, and malware cannot be hidden.
        "not-relevant" => None,
        "keep-waiting" | "resume" | "revoke" | "untrust" => None,
        "protection" if c["on"] == true => None,
        "protection" => Some("turn off all protection, so packages download unchecked".into()),
        "allow" => Some(format!("allow {} {}", text("package"), text("version"))),
        "allow-all" => Some(format!("allow new versions without waiting for {} minutes", c["minutes"])),
        "rule" if (c["kind"] == "deny" && c["on"] == true) || (c["kind"] == "unsigned" && c["on"] == false) => None,
        "rule" if c["kind"] == "deny" => Some(format!("allow {} again, which you blocked", text("pattern"))),
        "rule" => Some(format!("use packages from {} without a signature", text("pattern"))),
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
    let now = match command["command"].as_str() {
        Some("set") => ask(json!({ "command": "settings" })).await?,
        Some("cover-repositories") => ask(json!({ "command": "repositories" })).await?,
        _ => Value::Null,
    };
    if let Some(reason) = confirmation(&command, &now) {
        command["confirmed"] = confirm(&reason).await.inspect_err(|e| guardian_log::info!(reason, "not confirmed: {e}"))?.into();
    }
    ask(command).await.inspect_err(|e| guardian_log::warn!("the service answered: {e}"))
}

const EITHER: &str = "a fingerprint or the password";
const FINGERPRINT: &str = "a fingerprint";
const PIN: &str = "the PIN";

/// Asks the person at the Mac, in the way they chose.
async fn confirm(reason: &str) -> Result<&'static str> {
    // Without the service, protection can only be switched off to reach the registries again. That must stay possible.
    let settings = match ask(json!({ "command": "settings" })).await {
        Ok(s) => s,
        Err(e) if e == "not-running" => Value::Null,
        Err(e) => return Err(e),
    };
    if settings["pin"] == true {
        return with_pin(reason).await.map(|()| PIN);
    }
    let Some(wanted) = settings["fingerprints"].as_str() else { return crate::bridge::call("confirm", reason).await.map(|_| EITHER) };
    known(wanted, &crate::bridge::call("fingerprint", reason).await?).map(|()| FINGERPRINT)
}

/// Asks for the PIN until it is right, the person gives up, or the service wants them to wait.
async fn with_pin(reason: &str) -> Result<()> {
    let mut text = format!("Guardian Shield is trying to {reason}.");
    loop {
        let pin = crate::bridge::call("pin", &text).await?;
        match ask(json!({ "command": "check-pin", "pin": pin })).await {
            Ok(_) => return Ok(()),
            Err(e) => text = format!("{} Guardian Shield is trying to {reason}.", wrong(&e).ok_or(e)?),
        }
    }
}

/// What to say before the next attempt. Nothing if there is none for now.
fn wrong(error: &str) -> Option<String> {
    match error.strip_prefix("pin-wrong ")?.parse().ok()? {
        0 => None,
        1 => Some("That was not the PIN. One attempt is left before you have to wait.".into()),
        left => Some(format!("That was not the PIN. {left} attempts are left before you have to wait.")),
    }
}

/// A finger that was added later does not count, since the password is enough to add one.
fn known(wanted: &str, now: &str) -> Result<()> {
    if wanted == now { Ok(()) } else { Err("fingerprints-changed".into()) }
}

/// Changes what a person confirms with. The present way has to agree first.
pub async fn confirm_with(way: &str) -> Result<Value> {
    let settings = ask(json!({ "command": "settings" })).await?;
    let (fingerprints, pin, how) = match way {
        "fingerprint" => {
            // Without a set to compare with, a changed finger could take the place of the known ones.
            if settings["fingerprints"].is_string() {
                return Ok(json!({ "ok": true }));
            }
            if settings["pin"] == true {
                with_pin("accept your fingerprint instead of the PIN").await?;
            }
            // Agrees to the change and shows that the sensor works, in one go.
            let now = crate::bridge::call("fingerprint", "accept only your fingerprint from now on").await?;
            if now.is_empty() {
                return Err("no-fingerprint".into());
            }
            (Value::from(now), Value::Null, FINGERPRINT)
        }
        "pin" => {
            // An older service would drop the PIN and say that all is well.
            if !settings["pin"].is_boolean() {
                return Err("unknown variant: pin".into());
            }
            let how = confirm("change what you confirm with").await?;
            let new = crate::bridge::call("new-pin", "At least 6 characters, and not the password of this Mac. If you forget it, an administrator can remove it.").await?;
            (Value::Null, new.into(), how)
        }
        "password" => (Value::Null, Value::Null, confirm("accept the password of this Mac").await?),
        _ => return Err("unknown way to confirm".into()),
    };
    ask(json!({ "command": "confirm-with", "fingerprints": fingerprints, "pin": pin, "confirmed": how })).await
}

/// Calls `f` after every change, and when the service comes or goes. Never returns.
pub fn watch(f: impl Fn(bool)) {
    let mut before = None;
    loop {
        if let Ok(mut stream) = connect(APP)
            && let Ok(watch) = with_word(&mut stream, &json!({ "command": "watch" }))
            && stream.set_read_timeout(None).is_ok()
            && stream.write_all(format!("{watch}\n").as_bytes()).is_ok()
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
            json!({ "command": "rule", "kind": "deny", "pattern": "a", "on": false }),
            json!({ "command": "rule", "kind": "unsigned", "pattern": "a", "on": true }),
            json!({ "command": "protection", "on": false }),
            json!({ "command": "protection" }),
            json!({ "command": "set", "key": "min_age", "value": 6 * 86400 }),
            json!({ "command": "set", "key": "min_age", "value": 0 }),
            json!({ "command": "set", "key": "block_critical", "value": 0 }),
            json!({ "command": "set", "key": "require_https", "value": 0 }),
            json!({ "command": "set", "key": "signed:npm", "value": 0 }),
            json!({ "command": "set", "key": "signed", "value": 0 }),
            json!({ "command": "set", "key": "wait:homebrew", "value": 0 }),
            json!({ "command": "set", "key": "advisory_interval", "value": 86400 }),
            json!({ "command": "set", "key": "something-new", "value": 1 }),
            json!({ "command": "confirm-with" }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": "https://nexus.example.com/npm", "login": { "kind": "keep" } }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": null, "login": { "kind": "none" } }),
            json!({ "command": "allow-repository", "id": 1, "on": true }),
            json!({ "command": "allow-repository", "id": 1 }),
            json!({ "command": "repository-waits", "id": 1, "on": false }),
            json!({ "command": "cover-repositories", "ids": [1] }),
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
            json!({ "command": "set", "key": "signed:npm", "value": 1 }),
            json!({ "command": "allow-repository", "id": 1, "on": false }),
            json!({ "command": "repository-waits", "id": 1, "on": true }),
        ] {
            assert!(confirmation(&c, &now).is_none(), "{c}");
        }
        let now = json!([{ "id": 1, "status": "checked" }, { "id": 2, "status": "open" }]);
        for (ids, asks) in [(json!([1, 2]), false), (json!([1]), false), (json!([2]), true), (json!([]), true), (Value::Null, true)] {
            assert_eq!(confirmation(&json!({ "command": "cover-repositories", "ids": ids }), &now).is_some(), asks, "{ids}");
        }
    }

    #[test]
    fn a_connection_that_we_were_started_with_is_dropped() {
        let (a, mut b) = UnixStream::pair().unwrap();
        drop_connection(a.as_raw_fd());
        let _ = (&a).write_all(b"printed by us");
        assert_eq!(b.read(&mut [0; 9]).unwrap(), 0, "the other end sees that nobody is there");
        let file = tempfile::tempfile().unwrap();
        drop_connection(file.as_raw_fd());
        (&file).write_all(b"kept").unwrap();
        assert_eq!(file.metadata().unwrap().len(), 4, "a file or a terminal stays");
    }

    #[test]
    fn a_command_carries_the_word_of_the_service() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        b.write_all(b"{\"word\":\"abc\"}\n{\"next\":1}\n").unwrap();
        assert_eq!(with_word(&mut a, &json!({ "command": "overview" })).unwrap(), json!({ "command": "overview", "word": "abc" }));
        let mut line = String::new();
        BufReader::new(a).read_line(&mut line).unwrap();
        assert_eq!(line, "{\"next\":1}\n", "nothing of the next answer is lost");
    }
}

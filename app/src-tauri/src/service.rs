//! Talks to the background service, and decides what a person has to confirm first.

use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{fs::FileTypeExt, net::UnixStream},
    },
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

/// How long the service may take to say something.
const PATIENCE: Duration = Duration::from_secs(20);

/// The service recognizes this app and then tells it a word, which has to come back with every command. So no other
/// program can send one over a connection of ours. Looking at the app takes the service a moment, longer while the Mac is
/// busy, so the word is waited for: without it the command would be refused and lost.
fn with_word(stream: &mut UnixStream, command: &Value) -> std::io::Result<Value> {
    let (mut line, mut byte, mut command) = (Vec::new(), [0], command.clone());
    stream.set_read_timeout(Some(PATIENCE))?;
    // Byte by byte, so nothing of a later answer is taken.
    while line.len() < 256 && byte != *b"\n" {
        stream.read_exact(&mut byte)?;
        line.push(byte[0]);
    }
    command["word"] = serde_json::from_slice::<Value>(&line)?["word"].clone();
    Ok(command)
}

/// Blocks until the service has answered.
fn send(command: &Value, socket: &str) -> Result<Value> {
    let run = || -> std::io::Result<Value> {
        let mut stream = connect(socket).map_err(std::io::Error::other)?;
        let command = if socket == APP { with_word(&mut stream, command)? } else { command.clone() };
        stream.set_read_timeout(Some(PATIENCE))?;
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
    tauri::async_runtime::spawn_blocking(move || send(&command, APP)).await.map_err(|e| e.to_string())?
}

/// Like [`ask`], for a thread that may wait.
pub fn ask_now(command: &Value) -> Result<Value> {
    send(command, APP)
}

/// What the command line tool can ask too, which the app has no command of its own for.
pub async fn control(command: Value) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || send(&command, "control.sock")).await.map_err(|e| e.to_string())?
}

/// The last lines of the service's log. The command line tool can ask for them too.
pub async fn logs(lines: usize) -> Result<String> {
    let answer = tauri::async_runtime::spawn_blocking(move || send(&json!({ "command": "logs", "lines": lines }), "control.sock"))
        .await
        .map_err(|e| e.to_string())??;
    Ok(answer["lines"].as_str().unwrap_or_default().to_owned())
}

/// For everything that comes from a window or a notification.
pub async fn act(mut command: Value) -> Result<Value> {
    forget_agreement(&mut command);
    let now = match guardian_consent::compared_with(&command) {
        Some(question) => ask(json!({ "command": question })).await?,
        None => Value::Null,
    };
    if let Some(reason) = guardian_consent::reason(&command, &now) {
        confirm(&reason).await.inspect_err(|e| guardian_log::info!(reason, "not confirmed: {e}"))?.add_to(&mut command);
    }
    ask(command).await.inspect_err(|e| guardian_log::warn!("the service answered: {e}"))
}

/// The service writes this into its history, so no window may set it.
fn forget_agreement(command: &mut Value) {
    if let Some(c) = command.as_object_mut() {
        c.retain(|k, _| k != "confirmed" && k != "proof");
    }
}

/// Several versions that a person decided about. They agree once, to all that is allowed, and nothing changes if they don't.
pub async fn act_on_all(mut commands: Vec<Value>) -> Result<()> {
    commands.iter_mut().for_each(forget_agreement);
    if let Some(reason) = guardian_consent::reason_for_all(&commands)? {
        let agreed = confirm(&reason).await.inspect_err(|e| guardian_log::info!(reason, "not confirmed: {e}"))?;
        // The service looks at each command on its own, so each one says how the person agreed.
        for c in commands.iter_mut().filter(|c| guardian_consent::reason(c, &Value::Null).is_some()) {
            agreed.add_to(c);
        }
    }
    for c in commands {
        ask(c).await.inspect_err(|e| guardian_log::warn!("the service answered: {e}"))?;
    }
    Ok(())
}

/// How a person agreed.
enum Agreed {
    With(&'static str),
    /// The service checks it once more, together with the command.
    Pin(String),
}
const EITHER: Agreed = Agreed::With("a fingerprint or the password");
const FINGERPRINT: Agreed = Agreed::With("a fingerprint");

impl Agreed {
    fn add_to(&self, command: &mut Value) {
        match self {
            Self::With(how) => command["confirmed"] = (*how).into(),
            Self::Pin(pin) => (command["confirmed"], command["proof"]) = ("the PIN".into(), pin.as_str().into()),
        }
    }
}

/// Asks the person at the Mac, in the way they chose.
async fn confirm(reason: &str) -> Result<Agreed> {
    // Without the service, protection can only be switched off to reach the registries again. That must stay possible.
    let settings = match ask(json!({ "command": "settings" })).await {
        Ok(s) => s,
        Err(e) if e == "not-running" => Value::Null,
        Err(e) => return Err(e),
    };
    if settings["pin"] == true {
        return with_pin(reason).await;
    }
    let Some(wanted) = settings["fingerprints"].as_str() else { return crate::bridge::call("confirm", reason).await.map(|_| EITHER) };
    known(wanted, &crate::bridge::call("fingerprint", reason).await?).map(|()| FINGERPRINT)
}

/// Asks for the PIN until it is right, the person gives up, or the service wants them to wait.
async fn with_pin(reason: &str) -> Result<Agreed> {
    let mut text = format!("Guardian Shield is trying to {reason}.");
    loop {
        let pin = crate::bridge::call("pin", &text).await?;
        match ask(json!({ "command": "check-pin", "pin": pin })).await {
            Ok(_) => return Ok(Agreed::Pin(pin)),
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
            let pin = if settings["pin"] == true { Some(with_pin("accept your fingerprint instead of the PIN").await?) } else { None };
            // Agrees to the change and shows that the sensor works, in one go.
            let now = crate::bridge::call("fingerprint", "accept only your fingerprint from now on").await?;
            if now.is_empty() {
                return Err("no-fingerprint".into());
            }
            (Value::from(now), Value::Null, pin.unwrap_or(FINGERPRINT))
        }
        "pin" => {
            // An older service would drop the PIN and say that all is well.
            if !settings["pin"].is_boolean() {
                return Err("unknown variant: pin".into());
            }
            let how = confirm("change what you confirm with").await?;
            let new = crate::bridge::call(
                "new-pin",
                "At least 6 characters, and not the password of this Mac. If you forget it, an administrator can remove it.",
            )
            .await?;
            (Value::Null, new.into(), how)
        }
        "password" => (Value::Null, Value::Null, confirm("accept the password of this Mac").await?),
        _ => return Err("unknown way to confirm".into()),
    };
    let mut command = json!({ "command": "confirm-with", "fingerprints": fingerprints, "pin": pin });
    how.add_to(&mut command);
    ask(command).await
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

    #[test]
    fn a_word_that_comes_late_is_waited_for() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let service = std::thread::spawn(move || {
            // As when a build keeps the Mac busy.
            std::thread::sleep(Duration::from_millis(2500));
            b.write_all(b"{\"word\":\"late\"}\n").unwrap();
            b
        });
        assert_eq!(with_word(&mut a, &json!({ "command": "keep-waiting" })).unwrap()["word"], "late");
        drop(service.join().unwrap());
    }
}

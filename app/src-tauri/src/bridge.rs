//! Calls into `bridge.swift`.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char},
    sync::{Mutex, OnceLock},
};
use tokio::sync::oneshot;

unsafe extern "C" {
    fn gs_bridge(command: *const c_char, argument: *const c_char, id: u64, reply: extern "C" fn(u64, bool, *const c_char));
    fn gs_opened_at_login() -> bool;
    fn gs_keep_front();
    fn gs_give_front_back();
    fn gs_notifications(chosen: extern "C" fn(*const c_char));
}

type Answer = Result<String, String>;
#[derive(Default)]
struct Calls {
    next: u64,
    open: HashMap<u64, oneshot::Sender<Answer>>,
}
static CALLS: Mutex<Option<Calls>> = Mutex::new(None);
static CHOSEN: OnceLock<fn(&str)> = OnceLock::new();

fn text(p: *const c_char) -> String {
    // SAFETY: Swift passes a string that is valid during the call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

extern "C" fn reply(id: u64, ok: bool, answer: *const c_char) {
    let call = CALLS.lock().unwrap().as_mut().and_then(|c| c.open.remove(&id));
    if let Some(call) = call {
        let _ = call.send(if ok { Ok(text(answer)) } else { Err(text(answer)) });
    }
}

pub async fn call(command: &str, argument: &str) -> Answer {
    let (tx, rx) = oneshot::channel();
    let id = {
        let mut calls = CALLS.lock().unwrap();
        let calls = calls.get_or_insert_default();
        calls.next += 1;
        calls.open.insert(calls.next, tx);
        calls.next
    };
    // A name from a registry could contain a zero, which ends a string in C.
    let c = |s: &str| CString::new(s.replace('\0', "")).unwrap_or_default();
    let (command, argument) = (c(command), c(argument));
    // SAFETY: Swift copies both strings before it returns, and answers once.
    unsafe { gs_bridge(command.as_ptr(), argument.as_ptr(), id, reply) };
    rx.await.unwrap_or_else(|_| Err("no answer".into()))
}

/// Remembers which app is in front, before we take its place. Only from the main thread.
pub fn keep_front() {
    // SAFETY: this call has no conditions.
    unsafe { gs_keep_front() }
}

/// Puts that app in front again, if we are still there. Only from the main thread.
pub fn give_front_back() {
    // SAFETY: this call has no conditions.
    unsafe { gs_give_front_back() }
}

/// macOS says so only while the app starts, so this has to be asked during setup.
pub fn opened_at_login() -> bool {
    // SAFETY: this call has no conditions.
    unsafe { gs_opened_at_login() }
}

/// `chosen` gets the pressed button and what the notification was about.
pub fn notifications(chosen: fn(&str)) {
    extern "C" fn pressed(p: *const c_char) {
        if let Some(f) = CHOSEN.get() {
            f(&text(p));
        }
    }
    let _ = CHOSEN.set(chosen);
    // SAFETY: this call has no conditions.
    unsafe { gs_notifications(pressed) }
}

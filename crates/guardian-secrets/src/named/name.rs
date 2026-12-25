//! What the name of a setting says is in it.

use crate::values::{ABOUT, words};

/// Words at the end of a name that say it is about a secret, and not one.
const ABOUT_ONE: &[&str] = &[
    "field",
    "label",
    "input",
    "hint",
    "placeholder",
    "title",
    "message",
    "msg",
    "error",
    "prompt",
    "pattern",
    "rule",
    "policy",
    "column",
    "param",
    "parameter",
    "attr",
    "attribute",
    "class",
    "style",
    "event",
    "mode",
    "method",
    "mask",
    "icon",
    "view",
    "button",
    "page",
    "screen",
    "route",
    "status",
    "count",
    "limit",
    "size",
    "env",
    "var",
    "variable",
    "format",
    "kind",
    "description",
    "help",
    "selector",
    "location",
    "source",
    "provider",
    "manager",
    "service",
    "store",
    "required",
    "enabled",
    "min",
    "max",
];
/// Words anywhere in a name that say it is no real one, or none that matters.
const NOT_ONE: &[&str] = &[
    "public",
    "hash",
    "hashed",
    "digest",
    "checksum",
    "fake",
    "dummy",
    "mock",
    "test",
    "testing",
    "example",
    "sample",
    "next",
    "page",
    "continuation",
    "sync",
    "cancel",
    "cancellation",
    "csrf",
    "xsrf",
    "design",
    "color",
];

/// Whether `name` says that a secret is in it: `Some(true)` for a password, `Some(false)` for a token or key.
pub fn says(name: &str) -> Option<bool> {
    // The folders of the shell.
    if matches!(name, "PWD" | "OLDPWD") {
        return None;
    }
    let words = words(name);
    let last = words.last()?.as_str();
    if ABOUT.contains(&last) || ABOUT_ONE.contains(&last) || words.iter().any(|w| NOT_ONE.contains(&w.as_str())) {
        return None;
    }
    let ends = |ends: &[&str]| words.iter().any(|w| ends.iter().any(|e| w.ends_with(e)));
    if ends(&["password", "passwd", "passphrase", "pwd"]) || words.iter().any(|w| w == "pass") {
        return Some(true);
    }
    let key = words.windows(2).any(|two| two[1] == "key" && ["api", "access", "secret", "private", "auth"].contains(&two[0].as_str()));
    (key || ends(&["token", "secret", "credential", "credentials", "apikey", "secretkey", "accesskey", "privatekey"])).then_some(false)
}

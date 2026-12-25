//! What counts as a secret, and what may be shown of one.
//!
//! Nothing here cuts text at a byte position: a panic would print the text.

use crate::{Kind, forms};

/// Shorter than this after its start, and it is some other text that begins the same way.
const MIN_TOKEN: usize = 16;

/// The public start of the token that `value` is: of a known form, or cut off or changed after a start that names in
/// code do not have. Shown in hints.
pub fn prefix(value: &str) -> Option<&'static str> {
    let exact = forms::find(value).into_iter().find(|m| m.at == 0 && !m.prefix.is_empty()).map(|m| m.prefix);
    let token = |rest: &str| rest.len() >= MIN_TOKEN && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.=+/".contains(&b));
    let clear = |p: &&str| p.len() >= 4 && p.ends_with(['_', '-']) && value.strip_prefix(*p).is_some_and(token);
    exact.or_else(|| forms::start(value).filter(clear))
}

pub fn hint(secret: &str) -> String {
    format!("{}…", prefix(secret).unwrap_or_default())
}

pub fn is_variable_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Points at a secret that is kept somewhere else.
fn is_reference(value: &str) -> bool {
    value.starts_with("op://")
        || value.starts_with("pass://")
        || value.starts_with("$(")
        || value.starts_with('`')
        || value.contains("${")
        || value.strip_prefix('$').is_some_and(is_variable_name)
}

fn is_placeholder(value: &str) -> bool {
    let filler = |s: &str| s.chars().all(|c| matches!(c, 'x' | 'X' | '*' | '.' | '-' | '_'));
    let rest = forms::start(value).and_then(|p| value.strip_prefix(p)).unwrap_or(value);
    let around = |open: &str, close: &str| value.starts_with(open) && value.ends_with(close);
    if filler(rest)
        || value.ends_with("...")
        || value.contains('…')
        || around("<", ">")
        || around("{{", "}}")
        || (value.len() > 2 && around("%", "%"))
    {
        return true;
    }
    let plain: String = value.chars().filter(|c| !matches!(c, '-' | '_' | ' ')).collect::<String>().to_ascii_lowercase();
    let yours = plain.starts_with("your") && ["token", "password", "secret", "key", "here"].iter().any(|w| plain.contains(w));
    yours
        || ["changeme", "replaceme", "replacewith", "insert"].iter().any(|s| plain.starts_with(s))
        || [
            "password",
            "secret",
            "token",
            "example",
            "dummy",
            "test",
            "none",
            "null",
            "nil",
            "true",
            "false",
            "todo",
            "fixme",
            "redacted",
            "placeholder",
        ]
        .contains(&plain.as_str())
}

/// Worth reporting: not empty, not a reference and not a placeholder.
pub fn is_real(value: &str) -> bool {
    !value.trim().is_empty() && !is_reference(value) && !is_placeholder(value)
}

/// The password in `scheme://user:password@host`.
fn url_password(value: &str) -> Option<&str> {
    let (_, after) = value.split_once("://")?;
    let authority = after.split(['/', '?', '#']).next()?;
    let (user, password) = authority.rsplit_once('@')?.0.split_once(':')?;
    (user != password && is_real(password)).then_some(password)
}

/// The words of `SIGNING_KEY`, `signing.key` or `signingKey`.
pub(crate) fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && lower) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().into_iter().for_each(|w| w.push(c.to_ascii_lowercase()));
        }
        lower = c.is_lowercase() || c.is_numeric();
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Last words of names that say where a secret is or what it is called, not the secret.
pub(crate) const ABOUT: &[&str] = &[
    "id", "file", "path", "dir", "url", "uri", "name", "alias", "ttl", "expiry", "expires", "timeout", "type", "length", "sock",
    "endpoint", "regex", "prefix", "header",
];

/// What a name says is in it.
fn kind_by_name(name: &str) -> Option<Kind> {
    let words = words(name);
    if words.last().is_none_or(|w| ABOUT.contains(&w.as_str())) || matches!(name, "PWD" | "OLDPWD") {
        return None;
    }
    let any = |ends: &[&str], is: &[&str]| words.iter().any(|w| ends.iter().any(|e| w.ends_with(e)) || is.contains(&w.as_str()));
    if any(&["password", "passwd", "passphrase"], &["pass", "pwd"]) {
        Some(Kind::Password)
    } else if any(&["token"], &["pat"]) {
        Some(Kind::Token)
    } else {
        any(&["secret", "apikey", "secretkey", "accesskey", "privatekey"], &["key"]).then_some(Kind::Secret)
    }
}

/// Whether a named value is a secret, and which part of the value it is.
pub fn judge<'a>(name: &str, value: &'a str) -> Option<(Kind, &'a str)> {
    if !is_real(value) {
        return None;
    }
    if value.starts_with("-----BEGIN") {
        // A PGP block does not say whether it has a passphrase.
        let kind = if value.contains("PGP PRIVATE") { Kind::Secret } else { Kind::PrivateKey };
        return (value.contains("PRIVATE KEY") && !value.contains("ENCRYPTED")).then_some((kind, value));
    }
    if prefix(value).is_some() {
        return Some((Kind::Token, value));
    }
    if value.contains("://") {
        return url_password(value).map(|p| (Kind::Password, p));
    }
    let kind = kind_by_name(name)?;
    let path = value.starts_with('/') || value.starts_with("~/") || value.starts_with("./");
    let number = value.chars().all(|c| c.is_ascii_digit());
    (kind == Kind::Password || !(path || number)).then_some((kind, value))
}

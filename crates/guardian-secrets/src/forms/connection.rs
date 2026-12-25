//! Addresses with a password in them, as of a database: `scheme://user:password@host`. A warning only, since many are
//! made up for tests. Those of this Mac and placeholders are left alone.

use super::*;
use crate::values::is_real;

const SCHEMES: &[&str] = &[
    "postgres",
    "postgresql",
    "mysql",
    "mariadb",
    "mongodb",
    "mongodb+srv",
    "redis",
    "rediss",
    "amqp",
    "amqps",
    "ldap",
    "ldaps",
    "smtp",
    "smtps",
    "ftp",
    "ftps",
    "http",
    "https",
];
/// Passwords that stand in documentation and in setups for trying things out.
const USUAL: &[&str] = &[
    "password", "passwd", "pass", "pwd", "secret", "changeme", "postgres", "mysql", "root", "admin", "guest", "test", "example", "user",
    "redis", "mongo", "123456", "12345678",
];

/// A server that is not only on this Mac or in a text about one.
fn is_elsewhere(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let made_up = ["example.com", "example.org", "example.net", ".example", ".test", ".invalid", ".local", ".localhost"];
    // A name without a dot is `localhost`, or a container of this Mac.
    host.contains('.')
        && !host.starts_with("127.")
        && host != "0.0.0.0"
        && !made_up.iter().any(|m| host.ends_with(m) || host == m.trim_start_matches('.'))
}

fn password(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    if !SCHEMES.contains(&behind(text, at, |b| is_alphanumeric(b) || b == b'+')) {
        return None;
    }
    let from = at + mark.len();
    let authority =
        ahead(text, from, |b| b.is_ascii_graphic() && !matches!(b, b'/' | b'?' | b'#' | b'"' | b'\'' | b'`' | b'<' | b'>' | b'\\'));
    let (login, server) = authority.rsplit_once('@')?;
    let (user, password) = login.split_once(':')?;
    let host = server.split([':', ',', ')', ']', ';']).next()?;
    let filled =
        password.contains(['{', '}', '$', '*', '[']) || password.contains("%s") || password.to_ascii_lowercase().starts_with("your");
    let usual = USUAL.iter().any(|u| password.eq_ignore_ascii_case(u));
    let real = password.len() >= 4 && password != user && !filled && !usual && is_real(password) && is_elsewhere(host);
    real.then(|| Found { at: from + user.len() + 1, secret: password.to_owned(), prefix: "", sure: false })
}

pub(super) const ISSUER: Issuer = Issuer::warns("", &[Form::around("password in an address", &["://"], password)]);

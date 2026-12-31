//! Private keys: in the text form that starts with `-----BEGIN`, also inside a JSON value or encoded once more, and in
//! the form of PuTTY.

use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

const KIND: &str = "private key";
/// Enough of a key to be one. Code that only names the first line has none of this.
const LEAST: usize = 48;
const MOST: usize = 8192;

/// A whole line or piece of base64.
fn is_part(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(super::is_base64)
}

/// A line without its number, as agents and tools show files: `12`, a tab or an arrow, and the line.
fn unnumbered(line: &str) -> &str {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let after = ["\t", "\\t", "→"].iter().find_map(|sign| rest.strip_prefix(sign));
    after.filter(|_| rest.len() < line.len()).unwrap_or(line)
}

/// The base64 lines after the first line of a key, joined.
fn material(after: &str) -> String {
    // In JSON the line ends are written out.
    let after =
        if after.starts_with("\\n") || after.starts_with("\\r") { after.replace("\\r", "").replace("\\n", "\n") } else { after.to_owned() };
    let mut body = String::new();
    for line in after.lines().take(200) {
        // As it stands in source code: in quotes, maybe joined with `+`.
        let line = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '+' | '\\' | ';'));
        let line = unnumbered(line);
        if line.is_empty() {
            continue;
        }
        let part = line.split(['"', '\'', '-', '\\']).next().unwrap_or_default();
        // The last line of a key is often short.
        if is_part(part) && (part.len() >= 16 || !body.is_empty()) {
            body.push_str(part);
        } else if !(body.is_empty() && line.contains(':')) {
            break;
        }
        // Headers such as `Proc-Type:` come before the key. Its end closes it.
        if body.len() >= MOST || (!body.is_empty() && part.len() < line.len()) {
            break;
        }
    }
    body
}

fn key(at: usize, body: String) -> Option<Found> {
    (body.len() >= LEAST).then_some(Found { at, secret: body, prefix: "", sure: true })
}

/// As much of the text as a key can take up, so that the rest of a file is not read for each one.
fn head(text: &str) -> &str {
    &text[..text.floor_char_boundary(4 * MOST)]
}

/// The key in what follows `-----BEGIN `, if it names a private one.
fn block(after: &str) -> Option<String> {
    // A name is short, so no more than that is looked at.
    let end = after[..after.floor_char_boundary(128)].split('\n').next()?.find("-----")?;
    let name = &after[..end];
    (name.ends_with("PRIVATE KEY") || name.ends_with("PRIVATE KEY BLOCK")).then(|| material(head(&after[end + 5..])))
}

fn begin(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    key(at, block(&text[at + mark.len()..])?)
}

/// The whole of such a text in base64, as settings of a cluster or a build server keep it.
fn encoded(text: &str, at: usize, _: &'static str) -> Option<Found> {
    let run = ahead(text, at, super::is_base64);
    let decoded = STANDARD.decode(run.get(..run.len() / 4 * 4)?).ok()?;
    let inner = String::from_utf8_lossy(&decoded);
    block(inner.strip_prefix("-----BEGIN ")?).filter(|body| body.len() >= LEAST)?;
    // What is told is the text as it stands, so that it can be looked for again.
    key(at, run.to_owned())
}

/// The files of PuTTY, which list their private part after a line that counts it.
fn putty(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    // The number of the format follows the name.
    if !text[at + mark.len()..].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let file = head(&text[at..]).replace("\\r", "").replace("\\n", "\n");
    let mut lines = file.lines().skip_while(|l| !l.starts_with("Private-Lines:")).skip(1);
    let body: String = std::iter::from_fn(|| lines.next().map(str::trim).filter(|l| is_part(l))).collect();
    (body.len() >= 32).then_some(Found { at, secret: body, prefix: "", sure: true })
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "",
    &[
        Form::around(KIND, &["-----BEGIN "], begin),
        Form::around(KIND, &["LS0tLS1CRUdJTi"], encoded),
        Form::around(KIND, &["PuTTY-User-Key-File-"], putty),
    ],
);

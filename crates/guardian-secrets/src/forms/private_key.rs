//! Private keys in the text form that starts with `-----BEGIN`, also inside a JSON value.

use super::Match;

/// Enough of a key to be one. Code that only names the first line has none of this.
const LEAST: usize = 48;
const MOST: usize = 8192;

fn is_base64(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// The base64 lines after the first line of a key, joined.
fn material(after: &str) -> String {
    // In JSON the line ends are written out.
    let after = if after.starts_with("\\n") || after.starts_with("\\r") { after.replace("\\r", "").replace("\\n", "\n") } else { after.to_owned() };
    let mut body = String::new();
    for line in after.lines().take(200) {
        // As it stands in source code: in quotes, maybe joined with `+`.
        let line = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '+' | '\\' | ';'));
        if line.is_empty() {
            continue;
        }
        let part = line.split(['"', '\'', '-', '\\']).next().unwrap_or_default();
        // The last line of a key is often short.
        if is_base64(part) && (part.len() >= 16 || !body.is_empty()) {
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

pub(super) fn find(text: &str, found: &mut Vec<Match>) {
    for (at, begin) in text.match_indices("-----BEGIN ") {
        let after = &text[at + begin.len()..];
        let Some(end) = after.split('\n').next().and_then(|line| line.find("-----")) else { continue };
        let name = &after[..end];
        if !(name.ends_with("PRIVATE KEY") || name.ends_with("PRIVATE KEY BLOCK")) {
            continue;
        }
        let body = material(&after[end + 5..]);
        if body.len() >= LEAST {
            found.push(Match { at, kind: "private key", secret: body, prefix: "", sure: true });
        }
    }
}

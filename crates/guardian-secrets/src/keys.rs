//! Whether a private key in a file can be used as it stands, without a passphrase.

use base64::{Engine as _, prelude::BASE64_STANDARD};

/// The OpenSSH format starts with a name, then the length and name of the cipher. `none` means no passphrase.
/// Only that start is decoded, never the key.
fn has_no_cipher<'a>(body: impl Iterator<Item = &'a str>) -> bool {
    let start: String = body.flat_map(|l| l.trim().chars()).take(48).collect();
    let bytes = BASE64_STANDARD.decode(start).unwrap_or_default();
    bytes.strip_prefix(b"openssh-key-v1\0").is_some_and(|rest| rest.starts_with(b"\0\0\0\x04none"))
}

/// `begin` is the first line of a PEM block, `body` the lines after it.
pub fn is_open<'a>(begin: &str, mut body: impl Iterator<Item = &'a str>) -> bool {
    match begin.trim_end() {
        "-----BEGIN OPENSSH PRIVATE KEY-----" => has_no_cipher(body),
        // The older formats say in a header line that they are encrypted.
        "-----BEGIN RSA PRIVATE KEY-----" | "-----BEGIN DSA PRIVATE KEY-----" | "-----BEGIN EC PRIVATE KEY-----" => {
            !body.any(|l| l.contains("ENCRYPTED"))
        }
        "-----BEGIN PRIVATE KEY-----" => true,
        _ => false,
    }
}

/// The same for a key that starts somewhere in a text, also inside a quoted value. Forms that cannot say, such as
/// PGP blocks, count as open.
pub fn is_open_in(text: &str) -> bool {
    // As much as holds the headers and the start of the key.
    let head = text[..text.floor_char_boundary(1024)].replace("\\r", "").replace("\\n", "\n");
    if head.starts_with("PuTTY-User-Key-File-") {
        return head.contains("Encryption: none");
    }
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default();
    let Some(end) = first.get(11..).and_then(|rest| rest.find("-----")) else { return true };
    let (begin, rest) = first.split_at(11 + end + 5);
    if begin.contains("PGP") {
        return true;
    }
    is_open(begin, std::iter::once(rest).filter(|r| !r.is_empty()).chain(lines).take_while(|l| !l.contains("-----END")))
}

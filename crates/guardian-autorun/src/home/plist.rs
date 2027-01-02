//! Property lists, also binary ones. macOS turns them into XML, which is read here: as JSON, a date or a piece of data in
//! one would make the whole of it fail.

use crate::sources::xml::{self, Tag};
use std::{
    io::{Read as _, Write as _},
    process::{Command, Stdio},
    thread,
};

const DEPTH: usize = 32;
/// A small binary list can stand for a very large one.
const MOST: u64 = 4 << 20;

#[derive(Debug, PartialEq)]
pub enum Value {
    Text(String),
    Switch(bool),
    List(Vec<Value>),
    Table(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Self::Table(all) => all.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Value] {
        match self {
            Self::List(all) => all,
            _ => &[],
        }
    }
}

/// The list as XML, by `plutil`, which gets the bytes that were read here and no name of a file.
fn converted(bytes: &[u8]) -> Option<String> {
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-convert", "xml1", "-o", "-", "--", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
    let bytes = bytes.to_vec();
    // Written from another thread: neither side may wait for the other.
    let writer = thread::spawn(move || input.write_all(&bytes));
    let mut out = Vec::new();
    let read = output.take(MOST + 1).read_to_end(&mut out);
    let small = read.is_ok() && out.len() as u64 <= MOST;
    if !small {
        let _ = child.kill();
    }
    let done = child.wait().ok()?.success();
    let _ = writer.join();
    (small && done).then(|| String::from_utf8_lossy(&out).into_owned())
}

/// The value that starts with this tag.
fn value<'a>(tag: &Tag<'a>, rest: &mut impl Iterator<Item = Tag<'a>>, depth: usize) -> Option<Value> {
    if tag.closing || depth > DEPTH {
        return None;
    }
    match tag.name {
        "dict" => {
            let mut all = Vec::new();
            loop {
                let key = rest.next()?;
                if key.closing {
                    return Some(Value::Table(all));
                }
                let name = (key.name == "key").then(|| key.text())?;
                rest.next()?;
                let inside = rest.next()?;
                all.push((name, value(&inside, rest, depth + 1)?));
            }
        }
        "array" => {
            let mut all = Vec::new();
            loop {
                let inside = rest.next()?;
                if inside.closing {
                    return Some(Value::List(all));
                }
                all.push(value(&inside, rest, depth + 1)?);
            }
        }
        name => {
            let value = match name {
                "true" => Value::Switch(true),
                "false" => Value::Switch(false),
                "string" => Value::Text(tag.text()),
                // These are laid out over lines.
                "integer" | "real" | "date" | "data" => Value::Text(tag.text().split_whitespace().collect()),
                _ => return None,
            };
            rest.next()?;
            Some(value)
        }
    }
}

pub fn parse(xml: &str) -> Option<Value> {
    let mut tags = xml::tags(xml).skip_while(|t| t.name == "plist");
    let first = tags.next()?;
    value(&first, &mut tags, 0)
}

pub fn read(bytes: &[u8]) -> Option<Value> {
    parse(&converted(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
 <key>Label</key><string>a &amp; b</string>
 <key>ProgramArguments</key><array><string>/bin/sh</string><string>-c</string><string/></array>
 <key>RunAtLoad</key><true/>
 <key>When</key><date>2027-01-01T00:00:00Z</date>
 <key>Blob</key><data>aGk=</data>
 <key>Empty</key><dict/>
</dict></plist>"#;

    #[test]
    fn reads_lists_as_text_and_binary() {
        let told = parse(LIST).unwrap();
        assert_eq!(told.get("Label").and_then(Value::text), Some("a & b"));
        assert_eq!(told.get("ProgramArguments").unwrap().list().len(), 3);
        assert_eq!(told.get("RunAtLoad"), Some(&Value::Switch(true)));
        assert_eq!(told.get("Empty"), Some(&Value::Table(Vec::new())));
        // `plutil` sorts the names.
        let converted = read(LIST.as_bytes()).unwrap();
        for name in ["Label", "ProgramArguments", "RunAtLoad", "When", "Blob", "Empty"] {
            assert_eq!(converted.get(name), told.get(name), "{name}");
        }

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.plist");
        std::fs::write(&file, LIST).unwrap();
        assert!(Command::new("/usr/bin/plutil").args(["-convert", "binary1"]).arg(&file).status().unwrap().success());
        let binary = std::fs::read(&file).unwrap();
        assert!(binary.starts_with(b"bplist00"));
        assert_eq!(read(&binary), Some(converted));
    }

    #[test]
    fn stands_what_is_not_a_list() {
        assert_eq!(read(b"bplist00 no"), None);
        assert_eq!(read(b""), None);
        assert_eq!(read(&[0xff; 100_000]), None);
        for part in ["<plist><dict>", "<plist><array>", "<dict><key>", "<array></dict>", "<plist>"] {
            let _ = parse(&part.repeat(100_000));
        }
    }
}

//! Sets one entry of the outer object of a file of JSON with comments, as editors write their settings. Everything else
//! stays as it is written, and entries further inside are not touched.

use guardian_format::jsonc::{self, Document};
use serde::{
    Deserialize,
    de::{Deserializer, MapAccess, Visitor},
};
use serde_json::value::RawValue;
use std::fmt;

/// The entries of the outer object in their order, also a name that is there twice.
struct Entries<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Entries<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut all = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    all.push(entry);
                }
                Ok(Entries(all))
            }
        }
        from.deserialize_map(Object)
    }
}

/// Whether the next sign after what this starts with is a comma, comments left aside.
fn comma_follows(mut rest: &str) -> bool {
    loop {
        rest = rest.trim_start();
        rest = if let Some(comment) = rest.strip_prefix("//") {
            comment.split_once('\n').map_or("", |(_, after)| after)
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.split_once("*/").map_or("", |(_, after)| after)
        } else {
            return rest.starts_with(',');
        };
    }
}

/// What is in front of the entry whose value starts here, if the entry has a line of its own.
fn indent(text: &str, value: usize) -> Option<&str> {
    let line = &text[text[..value].rfind('\n').map_or(0, |i| i + 1)..value];
    let entry = line.trim_start();
    entry.starts_with('"').then(|| &line[..line.len() - entry.len()])
}

/// The file with `value`, which is JSON, for this name, and the value that was there. `None` if the file is not an object,
/// if nothing changes, or if something else would.
pub(super) fn set(text: &str, name: &str, value: &str) -> Option<(String, Option<String>)> {
    const INDENT: &str = "    ";
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let file = Document::new(text);
    // Nothing at all, or only comments.
    if file.json().trim().is_empty() {
        let gap = if text.is_empty() || text.ends_with('\n') { "" } else { end };
        return Some((format!("{text}{gap}{{{end}{INDENT}\"{name}\": {value}{end}}}{end}"), None));
    }
    let Entries(entries) = serde_json::from_str(file.json()).ok()?;
    let mut after = text.to_owned();
    let old = entries.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.get());
    if let Some(old) = old {
        after.replace_range(file.span(old)?, value);
    } else {
        let close = file.json().rfind('}')?;
        let line = text[..close].rfind('\n').map_or(0, |i| i + 1);
        let last = entries.last().map(|(_, v)| file.span(v.get())).unwrap_or_default();
        let indent = last.as_ref().and_then(|span| indent(text, span.start)).unwrap_or(INDENT);
        let entry = format!("{indent}\"{name}\": {value}");
        // Before the closing bracket, on a line of its own.
        if text[line..close].trim().is_empty() {
            after.insert_str(line, &format!("{entry}{end}"));
        } else {
            after.insert_str(close, &format!("{end}{entry}{end}"));
        }
        // It is earlier in the text, so its place has not moved.
        if let Some(span) = last.filter(|span| !comma_follows(&text[span.end..close])) {
            after.insert(span.end, ',');
        }
    }
    let others = |text: &str| {
        let mut all = jsonc::parse(text).ok()?;
        all.as_object_mut()?.remove(name);
        Some(all)
    };
    (after != text && others(text)? == others(&after)?).then(|| (after, old.map(str::to_owned)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_one_entry_of_the_outer_object() {
        for (before, after) in [
            ("", "{\n    \"a\": \"off\"\n}\n"),
            ("// mine", "// mine\n{\n    \"a\": \"off\"\n}\n"),
            ("{}", "{\n    \"a\": \"off\"\n}"),
            ("{\n}\n", "{\n    \"a\": \"off\"\n}\n"),
            ("{\n  \"b\": 1\n}\n", "{\n  \"b\": 1,\n  \"a\": \"off\"\n}\n"),
            ("{\n\t\"b\": 1, // why\n}\n", "{\n\t\"b\": 1, // why\n\t\"a\": \"off\"\n}\n"),
            ("{\n  \"b\": 1 // why\n  /* , */\n}", "{\n  \"b\": 1, // why\n  /* , */\n  \"a\": \"off\"\n}"),
            ("{\n  \"b\": 1 /* x */ , }", "{\n  \"b\": 1 /* x */ , \n  \"a\": \"off\"\n}"),
            ("{\"b\":{\"a\":1}}", "{\"b\":{\"a\":1},\n    \"a\": \"off\"\n}"),
            ("{\r\n  \"b\": 1\r\n}", "{\r\n  \"b\": 1,\r\n  \"a\": \"off\"\r\n}"),
            ("\u{feff}{\n  \"a\": \"on\" // é\n}", "\u{feff}{\n  \"a\": \"off\" // é\n}"),
            ("{\"a\":1,\"a\": [\n 2\n],\"b\":\"a\"}", "{\"a\":1,\"a\": \"off\",\"b\":\"a\"}"),
        ] {
            assert_eq!(set(before, "a", "\"off\"").map(|(text, _)| text).as_deref(), Some(after), "{before:?}");
        }
    }

    #[test]
    fn leaves_alone_what_it_cannot_change_for_certain() {
        for text in ["[1]", "{", "{\"b\": 1 \"c\": 2}", "1", "{\"a\": \"off\"}"] {
            assert_eq!(set(text, "a", "\"off\""), None, "{text}");
        }
        assert_eq!(set("{\"a\": \"on\"}", "a", "\"off\"").and_then(|(_, old)| old).as_deref(), Some("\"on\""));
    }
}

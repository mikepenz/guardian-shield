//! JSON with comments and commas before a closing bracket, as editors write their settings. The comments and those commas
//! are blanked out, and `serde_json` reads the rest, with its limit on how deep it may go.
//!
//! Anything else that an editor would forgive stays an error, also a comment that does not end.

use serde_json::Value;
use std::ops::Range;

/// The value of a file. Of two entries with the same name the last one counts.
pub fn parse(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(&plain(text))
}

/// A file as plain JSON in which everything is where it was, to tell where something is written:
///
/// ```
/// use serde_json::value::RawValue;
/// use std::collections::HashMap;
///
/// let file = guardian_format::jsonc::Document::new("{ // a task\n \"run\": \"make\" }");
/// let entries: HashMap<String, &RawValue> = serde_json::from_str(file.json()).unwrap();
/// assert_eq!(file.line(entries["run"].get()), Some(2));
/// ```
pub struct Document {
    json: String,
    /// Where the lines end.
    ends: Vec<usize>,
}

impl Document {
    pub fn new(text: &str) -> Self {
        let json = plain(text);
        let ends = json.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect();
        Self { json, ends }
    }

    /// As long as the file, with the same bytes at the same places apart from what was blanked.
    pub fn json(&self) -> &str {
        &self.json
    }

    /// The bytes of the file that a part of [`Self::json`] stands for, such as the text of a `RawValue` read from it.
    /// `None` for a text from anywhere else.
    pub fn span(&self, part: &str) -> Option<Range<usize>> {
        let start = (part.as_ptr() as usize).checked_sub(self.json.as_ptr() as usize)?;
        let end = start.checked_add(part.len())?;
        (end <= self.json.len()).then_some(start..end)
    }

    /// The line, from 1, on which a part of [`Self::json`] starts.
    pub fn line(&self, part: &str) -> Option<usize> {
        let start = self.span(part)?.start;
        Some(self.ends.partition_point(|end| *end < start) + 1)
    }
}

/// Spaces for everything but the ends of lines.
fn blank(bytes: &mut [u8]) {
    bytes.iter_mut().filter(|b| !matches!(b, b'\n' | b'\r')).for_each(|b| *b = b' ');
}

/// The text with comments, trailing commas and a byte order mark blanked. It goes over the text once.
fn plain(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    let mut at = 0;
    if text.starts_with('\u{feff}') {
        at = '\u{feff}'.len_utf8();
        blank(&mut out[..at]);
    }
    // The last sign outside of comments and white space, and the comma that a closing bracket would make one too many.
    let (mut last, mut comma) = (0, None);
    while let Some(&byte) = out.get(at) {
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => at += 1,
            b'/' if out.get(at + 1) == Some(&b'/') => {
                let end = out[at..].iter().position(|b| matches!(b, b'\n' | b'\r')).map_or(out.len(), |n| at + n);
                blank(&mut out[at..end]);
                at = end;
            }
            b'/' if out.get(at + 1) == Some(&b'*') => {
                // One that does not end is left in, so that the text does not parse.
                let Some(n) = out[at + 2..].windows(2).position(|w| w == b"*/") else { break };
                let end = at + 2 + n + 2;
                blank(&mut out[at..end]);
                at = end;
            }
            _ => {
                if matches!(byte, b'}' | b']')
                    && let Some(comma) = comma
                {
                    out[comma] = b' ';
                }
                // A comma with nothing before it is not a trailing one.
                comma = (byte == b',' && !matches!(last, 0 | b'[' | b'{' | b',' | b':')).then_some(at);
                last = byte;
                at += 1;
                if byte == b'"' {
                    while let Some(&inside) = out.get(at) {
                        at += if inside == b'\\' { 2 } else { 1 };
                        if inside == b'"' {
                            break;
                        }
                    }
                }
            }
        }
    }
    String::from_utf8(out).expect("only whole characters are blanked")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, value::RawValue};
    use std::collections::HashMap;

    #[test]
    fn leaves_out_comments_and_trailing_commas() {
        let text = "\u{feff}// é\n{\n  /* \"a\": 0,\n */ \"a\": \"//no /*no*/ \\\"// ,]\", # \n}";
        assert!(parse(text).is_err(), "# starts no comment");
        let value = parse(&text.replace('#', "// 😀")).unwrap();
        assert_eq!(value, json!({"a": "//no /*no*/ \"// ,]"}));
        for (text, wanted) in [
            ("[1, 2, ]", json!([1, 2])),
            ("[1, // c\n /* d */ ]", json!([1])),
            (r#"{"a":[{},],}"#, json!({"a":[{}]})),
            (r#"["a\\", "]",]"#, json!(["a\\", "]"])),
            ("1//", json!(1)),
            ("/**/[/**/]/**/", json!([])),
            ("// a\r1", json!(1)),
            (r#"{"a":1,"a":2}"#, json!({"a":2})),
        ] {
            assert_eq!(parse(text).unwrap(), wanted, "{text}");
        }
    }

    #[test]
    fn refuses_what_is_not_json_with_comments() {
        let texts = [
            "",
            "[,]",
            "{,}",
            "[1,,]",
            "[1,,2]",
            r#"{"a":,}"#,
            "1,",
            "[1] /* open",
            "/*/",
            "/",
            "[\"open",
            "\"open\\",
            "\"a\nb\"",
            "{a:1}",
        ];
        for text in texts {
            assert!(parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn tells_where_a_part_is_written() {
        let text = "// one\r\n{ /* two\nthree */ \"tasks\": [\n  {\"label\": \"é\"},\n  {\"label\": \"b\"}, // last\n ],\n}\n";
        let file = Document::new(text);
        assert_eq!(file.json().len(), text.len());
        let entries: HashMap<String, Vec<&RawValue>> = serde_json::from_str(file.json()).unwrap();
        let lines: Vec<_> = entries["tasks"].iter().map(|task| file.line(task.get())).collect();
        assert_eq!(lines, [Some(4), Some(5)]);
        let second = file.span(entries["tasks"][1].get()).unwrap();
        assert_eq!(&text[second], "{\"label\": \"b\"}");
        assert_eq!((file.line(file.json()), file.line("{}")), (Some(1), None));
    }

    #[test]
    fn stands_hostile_files() {
        for open in ["[", "{\"a\":"] {
            assert!(parse(&open.repeat(1_000_000)).is_err(), "deeply nested");
        }
        let deep = |depth| parse(&format!("{}{}", "[".repeat(depth), "]".repeat(depth)));
        assert!(deep(100).is_ok() && deep(100_000).is_err());
        for long in ["/*", "//", "\"", "\"\\", ",", "/", "*/"] {
            let _ = parse(&long.repeat(1_000_000));
        }
        assert_eq!(parse(&format!("[{}]", "1,/*x*/".repeat(200_000))).unwrap().as_array().unwrap().len(), 200_000);
        // Every beginning of a file, which cuts comments, strings and escapes in every place.
        let text = "\u{feff}{ // é\n \"a\\\"\": /* 😀 */ [1, \"\\u00e9\",], }";
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            assert_eq!(Document::new(&text[..end]).json().len(), end);
        }
    }
}

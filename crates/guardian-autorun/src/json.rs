//! Reading JSON with comments while keeping where each part is written.

use guardian_format::jsonc::Document;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

/// The most of a file that is kept with an entry.
const MOST_WRITTEN: usize = 64 << 10;

pub struct Json<'t> {
    text: &'t str,
    document: Document,
}

#[derive(Clone, Copy)]
pub struct Node<'a> {
    json: &'a Json<'a>,
    raw: &'a str,
}

impl<'t> Json<'t> {
    pub fn new(text: &'t str) -> Self {
        Self { text, document: Document::new(text) }
    }

    /// `None` if the file is not JSON, also with comments.
    pub fn root(&'t self) -> Option<Node<'t>> {
        let raw: &RawValue = serde_json::from_str(self.document.json()).ok()?;
        Some(Node { json: self, raw: raw.get() })
    }
}

impl<'a> Node<'a> {
    fn child(self, raw: &'a RawValue) -> Self {
        Self { json: self.json, raw: raw.get() }
    }

    /// The entries of an object in the order of the file. Empty for anything else.
    pub fn object(self) -> Vec<(String, Node<'a>)> {
        let Ok(all) = serde_json::from_str::<BTreeMap<String, &'a RawValue>>(self.raw) else { return Vec::new() };
        let mut all: Vec<_> = all.into_iter().map(|(name, raw)| (name, self.child(raw))).collect();
        all.sort_by_key(|(_, node)| node.raw.as_ptr());
        all
    }

    pub fn get(self, name: &str) -> Option<Node<'a>> {
        let mut all = serde_json::from_str::<BTreeMap<String, &'a RawValue>>(self.raw).ok()?;
        all.remove(name).map(|raw| self.child(raw))
    }

    pub fn array(self) -> Vec<Node<'a>> {
        let all = serde_json::from_str::<Vec<&'a RawValue>>(self.raw).unwrap_or_default();
        all.into_iter().map(|raw| self.child(raw)).collect()
    }

    /// The text of a string.
    pub fn string(self) -> Option<String> {
        serde_json::from_str(self.raw).ok()
    }

    /// A string, a number or a switch as text.
    pub fn scalar(self) -> Option<String> {
        self.string().or_else(|| (!self.raw.starts_with(['{', '[', 'n'])).then(|| self.raw.to_owned()))
    }

    pub fn is_true(self) -> bool {
        self.raw == "true"
    }

    /// The part as plain JSON.
    pub fn raw(self) -> &'a str {
        self.raw
    }

    /// From 1.
    pub fn line(self) -> usize {
        self.json.document.line(self.raw).unwrap_or(1)
    }

    /// The whole lines of the file that this is written on, comments and all.
    pub fn written(self) -> String {
        let Some(span) = self.json.document.span(self.raw) else { return String::new() };
        let text = self.json.text.as_bytes();
        let start = text[..span.start].iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
        let end = text[span.end..].iter().position(|b| *b == b'\n').map_or(text.len(), |at| span.end + at);
        String::from_utf8_lossy(&text[start..end.min(start + MOST_WRITTEN)]).into_owned()
    }
}

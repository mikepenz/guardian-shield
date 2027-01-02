//! The configuration files of Git, read as Git reads them, so that nothing it acts on is missed: `git` is never run on a
//! folder that is being looked at. One file at a time; the files it includes are named, not opened.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// A header such as `[filter "lfs"]`.
#[derive(Debug)]
pub struct Section {
    /// In small letters. Empty before the first header.
    pub name: String,
    /// As written in quotes, in which case matters.
    pub subsection: Option<String>,
    /// From 1, and 0 before the first header.
    pub line: usize,
    /// The name of all of its entries, for a header that Git cuts short.
    instead: Option<String>,
}

/// One line that sets something, with those it goes on over.
#[derive(Debug)]
pub struct Entry {
    pub section: Arc<Section>,
    name: String,
    /// `None` for a name without `=`, which means true.
    pub value: Option<String>,
    /// From 1, where the name is.
    pub line: usize,
}

impl Entry {
    /// In small letters.
    pub fn name(&self) -> &str {
        self.section.instead.as_deref().unwrap_or(&self.name)
    }

    /// As `git config --list` writes it: `filter.lfs.clean`.
    pub fn key(&self) -> String {
        let (section, name) = (&self.section.name, self.name());
        match &self.section.subsection {
            Some(subsection) => format!("{section}.{subsection}.{name}"),
            None if section.is_empty() => name.to_owned(),
            None => format!("{section}.{name}"),
        }
    }

    /// The value as Git's yes or no. `None` for anything but its usual words and whole numbers.
    pub fn bool(&self) -> Option<bool> {
        let Some(value) = self.value.as_deref() else { return Some(true) };
        match value.to_ascii_lowercase().as_str() {
            "true" | "yes" | "on" => Some(true),
            "false" | "no" | "off" | "" => Some(false),
            number => number.parse::<i64>().ok().map(|n| n != 0),
        }
    }

    /// The file that this entry includes, if it is an `include.path` or an `includeIf.….path`. Git reads it here, between
    /// the entry before and the one after.
    pub fn include(&self) -> Option<Include<'_>> {
        let path = self.value.as_deref().filter(|path| !path.is_empty() && self.name() == "path")?;
        match (self.section.name.as_str(), self.section.subsection.as_deref()) {
            ("include", None) => Some(Include { condition: None, path }),
            ("includeif", Some(condition)) => Some(Include { condition: Some(condition), path }),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Include<'a> {
    /// Such as `gitdir:~/work/`, which is for the caller to judge. `None` if the file is always read.
    pub condition: Option<&'a str>,
    /// As written.
    pub path: &'a str,
}

impl Include<'_> {
    /// Where the file is, named by the file `from`. `None` for `~someone` and `%(prefix)`, which this cannot tell.
    /// Nothing is looked up: whether to open it, and how often to go on from there, is for the caller.
    pub fn file(&self, from: &Path, home: &Path) -> Option<PathBuf> {
        if self.path == "~" {
            return Some(home.to_owned());
        }
        if let Some(rest) = self.path.strip_prefix("~/") {
            // Not `join`, which would start over at a second slash.
            return Some(home.join(rest.trim_start_matches('/')));
        }
        if self.path.starts_with('~') || self.path.starts_with("%(prefix)/") {
            return None;
        }
        Some(from.parent()?.join(self.path))
    }
}

#[derive(Debug)]
pub struct Config {
    /// In the order of the file, so that the last one of a name counts.
    pub entries: Vec<Entry>,
    /// The line at which Git gives up on the file. The entries before it are kept.
    pub error: Option<usize>,
}

/// Reads the text of one file. Git takes any bytes, so read the file with `String::from_utf8_lossy`: one stray byte in a
/// comment must not hide the rest. The text is gone over once, and what is kept grows only with its length.
pub fn read(text: &str) -> Config {
    let bytes = text.strip_prefix('\u{feff}').unwrap_or(text).as_bytes();
    let mut input = Input { bytes, at: 0, line: 1, end: false };
    let mut entries = Vec::new();
    let done = input.file(&mut entries);
    Config { entries, error: done.is_none().then_some(input.line) }
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
    /// One more than the ends of lines that were read, which is how Git counts them.
    line: usize,
    end: bool,
}

/// What Git takes for white space.
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// A letter of a name.
fn key(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

/// C ends a text at the first zero, and so does Git with a name or a value.
fn text(mut bytes: Vec<u8>) -> String {
    if let Some(zero) = bytes.iter().position(|b| *b == 0) {
        bytes.truncate(zero);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

impl Input<'_> {
    /// The next byte, with one end of line for `\r\n`, and one whenever the file has ended.
    fn next(&mut self) -> u8 {
        let byte = match self.bytes.get(self.at) {
            Some(b'\r') if self.bytes.get(self.at + 1) == Some(&b'\n') => {
                self.at += 2;
                b'\n'
            }
            Some(&byte) => {
                self.at += 1;
                byte
            }
            None => {
                self.end = true;
                b'\n'
            }
        };
        if byte == b'\n' {
            self.line += 1;
        }
        byte
    }

    /// Gives up on the line that has just ended, not on the one after it.
    fn unfinished<T>(&mut self) -> Option<T> {
        self.line -= 1;
        None
    }

    /// `None` where Git gives up.
    fn file(&mut self, entries: &mut Vec<Entry>) -> Option<()> {
        let mut section = Arc::new(Section { name: String::new(), subsection: None, line: 0, instead: None });
        loop {
            match self.next() {
                b'\n' if self.end => return Some(()),
                byte if space(byte) => {}
                b'#' | b';' => while self.next() != b'\n' {},
                b'[' => section = Arc::new(self.header()?),
                first if first.is_ascii_alphabetic() => {
                    let line = self.line;
                    let (name, value) = self.entry(first)?;
                    entries.push(Entry { section: section.clone(), name, value, line });
                }
                _ => return None,
            }
        }
    }

    /// What follows `[`: `name]`, or `name "subsection"]`.
    fn header(&mut self) -> Option<Section> {
        let line = self.line;
        let mut full = Vec::new();
        loop {
            let byte = self.next();
            match byte {
                _ if self.end => return None,
                b']' if full.is_empty() => return None,
                b']' => break,
                byte if space(byte) => {
                    self.subsection(byte, &mut full)?;
                    break;
                }
                byte if key(byte) || byte == b'.' => full.push(byte.to_ascii_lowercase()),
                _ => return None,
            }
        }
        // A zero in the subsection cuts the whole key short: `[core "hookspath\0"] x` sets `core.hooksPath`.
        let cut = full.contains(&0);
        let mut full = text(full);
        let instead = if cut { full.rfind('.').map(|dot| full.split_off(dot)[1..].to_owned()) } else { None };
        let subsection = full.find('.').map(|dot| full.split_off(dot)[1..].to_owned());
        Some(Section { name: full, subsection, line, instead })
    }

    fn subsection(&mut self, mut byte: u8, full: &mut Vec<u8>) -> Option<()> {
        while space(byte) {
            if byte == b'\n' {
                return self.unfinished();
            }
            byte = self.next();
        }
        if byte != b'"' {
            return None;
        }
        full.push(b'.');
        loop {
            match self.next() {
                b'"' => break,
                b'\n' => return self.unfinished(),
                b'\\' => match self.next() {
                    b'\n' => return self.unfinished(),
                    byte => full.push(byte),
                },
                byte => full.push(byte),
            }
        }
        (self.next() == b']').then_some(())
    }

    /// `name`, or `name = value`.
    fn entry(&mut self, first: u8) -> Option<(String, Option<String>)> {
        let mut name = vec![first.to_ascii_lowercase()];
        let mut byte = self.next();
        while !self.end && key(byte) {
            name.push(byte.to_ascii_lowercase());
            byte = self.next();
        }
        while matches!(byte, b' ' | b'\t') {
            byte = self.next();
        }
        let value = match byte {
            b'\n' => None,
            b'=' => Some(self.value()?),
            _ => return None,
        };
        Some((text(name), value))
    }

    fn value(&mut self) -> Option<String> {
        let mut value = Vec::new();
        // Where the white space starts that is left out if nothing but a comment follows.
        let (mut quoted, mut comment, mut trailing) = (false, false, None);
        loop {
            match self.next() {
                b'\n' if quoted => return self.unfinished(),
                b'\n' => break,
                _ if comment => {}
                byte if space(byte) && !quoted => {
                    trailing.get_or_insert(value.len());
                    if !value.is_empty() {
                        value.push(byte);
                    }
                }
                b'#' | b';' if !quoted => comment = true,
                byte => {
                    trailing = None;
                    match byte {
                        b'"' => quoted = !quoted,
                        b'\\' => match self.next() {
                            // The line goes on.
                            b'\n' => {}
                            b't' => value.push(b'\t'),
                            b'n' => value.push(b'\n'),
                            b'b' => value.push(8),
                            byte @ (b'\\' | b'"') => value.push(byte),
                            _ => return None,
                        },
                        byte => value.push(byte),
                    }
                }
            }
        }
        value.truncate(trailing.unwrap_or(value.len()));
        Some(text(value))
    }
}

#[cfg(test)]
mod tests;

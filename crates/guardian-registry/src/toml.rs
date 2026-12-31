//! As much of TOML as it takes to find the versions that a manifest states, and on which line each one is. What it
//! does not understand it passes over: the tool that owns the file is the judge of whether it is right.

#[derive(Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    /// Only the strings in it, each with its line.
    List(Vec<(usize, String)>),
    /// A number, a truth value or a date.
    Other,
}

/// One value, with the names of all tables down to it. Inline tables are resolved like any other.
#[derive(Debug)]
pub struct Leaf {
    pub path: Vec<String>,
    pub line: usize,
    pub value: Value,
}

/// Values that hold values, deeper than any manifest goes.
const DEPTH: usize = 32;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
    leaves: Vec<Leaf>,
}

pub fn leaves(text: &str) -> Vec<Leaf> {
    let mut reader = Reader { text: text.as_bytes(), at: 0, line: 1, leaves: Vec::new() };
    let mut table = Vec::new();
    while let Some(next) = reader.skip(true) {
        let from = reader.at;
        if next == b'[' {
            while reader.peek() == Some(b'[') {
                reader.at += 1;
            }
            table = reader.key();
        } else {
            let key = reader.key();
            if reader.skip(false) == Some(b'=') && !key.is_empty() {
                reader.at += 1;
                let mut path = table.clone();
                path.extend(key);
                reader.value(path, 0);
                continue;
            }
        }
        // The rest of a header, or a line that says nothing to us.
        while reader.peek().is_some_and(|b| b != b'\n') {
            reader.at += 1;
        }
        reader.at = reader.at.max(from + 1);
    }
    reader.leaves
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    /// Goes to the next byte that says something, over line breaks too if asked.
    fn skip(&mut self, lines: bool) -> Option<u8> {
        while let Some(b) = self.peek() {
            match b {
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'\n' if lines => (self.at, self.line) = (self.at + 1, self.line + 1),
                b'#' => {
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }
                _ => return Some(b),
            }
        }
        None
    }

    /// A dotted name, each part bare or quoted.
    fn key(&mut self) -> Vec<String> {
        let mut parts = Vec::new();
        loop {
            match self.skip(false) {
                Some(b'"' | b'\'') => parts.push(self.string()),
                _ => {
                    let from = self.at;
                    while self.peek().is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                        self.at += 1;
                    }
                    if from == self.at {
                        return parts;
                    }
                    parts.push(String::from_utf8_lossy(&self.text[from..self.at]).into_owned());
                }
            }
            if self.skip(false) != Some(b'.') {
                return parts;
            }
            self.at += 1;
        }
    }

    /// Any of the four kinds of strings, from its first quote on.
    fn string(&mut self) -> String {
        let quote = self.text[self.at];
        let many = self.text[self.at..].starts_with(&[quote; 3]);
        self.at += if many { 3 } else { 1 };
        let mut out = Vec::new();
        while let Some(b) = self.peek() {
            if b == quote && (!many || self.text[self.at..].starts_with(&[quote; 3])) {
                self.at += if many { 3 } else { 1 };
                break;
            }
            if b == b'\n' {
                if !many {
                    break;
                }
                self.line += 1;
            }
            if b == b'\\' && quote == b'"' && matches!(self.text.get(self.at + 1), Some(b'"' | b'\\')) {
                self.at += 1;
            }
            out.push(self.text[self.at]);
            self.at += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn value(&mut self, path: Vec<String>, depth: usize) {
        let Some(first) = self.skip(false) else { return };
        let line = self.line;
        let value = match first {
            b'"' | b'\'' => Value::Text(self.string()),
            b'[' if depth < DEPTH => {
                self.at += 1;
                let mut items = Vec::new();
                while let Some(next) = self.skip(true) {
                    if next == b']' {
                        self.at += 1;
                        break;
                    }
                    let (from, line) = (self.at, self.line);
                    match next {
                        b'"' | b'\'' => items.push((line, self.string())),
                        // What is in a table or list of a list states nothing that counts here.
                        b'{' | b'[' => {
                            let kept = self.leaves.len();
                            self.value(Vec::new(), depth + 1);
                            self.leaves.truncate(kept);
                        }
                        _ => self.scalar(),
                    }
                    if self.skip(true) == Some(b',') {
                        self.at += 1;
                    }
                    self.at = self.at.max(from + 1);
                }
                Value::List(items)
            }
            b'{' if depth < DEPTH => {
                self.at += 1;
                while let Some(next) = self.skip(true) {
                    if next == b'}' {
                        self.at += 1;
                        break;
                    }
                    let from = self.at;
                    let key = self.key();
                    if self.skip(false) == Some(b'=') {
                        self.at += 1;
                        let mut inner = path.clone();
                        inner.extend(key);
                        self.value(inner, depth + 1);
                    }
                    if self.skip(true) == Some(b',') {
                        self.at += 1;
                    }
                    self.at = self.at.max(from + 1);
                }
                return;
            }
            _ => {
                self.scalar();
                Value::Other
            }
        };
        self.leaves.push(Leaf { path, line, value });
    }

    fn scalar(&mut self) {
        while self.peek().is_some_and(|b| !b",]}#\n".contains(&b)) {
            self.at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_way_to_write_a_table_and_knows_the_lines() {
        let text = "a = 1 # no\n[t.'u v']\nb = \"x\\\"y\"\nc.d = '''\ntwo\n'''\n[[w]]\ne = [ # c\n  \"f\", 2, { g = \"h\" },\n  'i' ]\nj = { k = \"l\", m = { n = true } }\n";
        let all: Vec<(String, usize, Value)> = leaves(text).into_iter().map(|l| (l.path.join("/"), l.line, l.value)).collect();
        let text = |s: &str| Value::Text(s.into());
        assert_eq!(
            all,
            [
                ("a".into(), 1, Value::Other),
                ("t/u v/b".into(), 3, text("x\"y")),
                ("t/u v/c/d".into(), 4, text("\ntwo\n")),
                ("w/e".into(), 8, Value::List(vec![(9, "f".into()), (10, "i".into())])),
                ("w/j/k".into(), 11, text("l")),
                ("w/j/m/n".into(), 11, Value::Other),
            ]
        );
    }

    #[test]
    fn ends_whatever_it_is_given() {
        for text in ["[", "a = \"", "a = [1,", "a = {b=", "= 2", "a = ]", "a = }", "\"\"\"", "[[[[", "a.=1"] {
            leaves(text);
        }
        leaves(&format!("a = {}", "[".repeat(100_000)));
        leaves(&format!("a = {}", "{b=".repeat(100_000)));
    }
}

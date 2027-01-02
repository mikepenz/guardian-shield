//! TOML as a tree that keeps the line of every value, with multi-line strings, arrays and inline tables. For files in
//! which a command must not be missed because of how it is written. [`super::toml`] is the quick reader of settings.
//!
//! Numbers, dates and switches stay as they are written. What is not TOML ends the reading at its line.

use std::collections::BTreeMap;

/// How deep arrays and tables may go.
const DEPTH: usize = 32;

#[derive(Debug, Clone)]
pub struct Node {
    /// From 1.
    pub line: usize,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub enum Value {
    Text(String),
    /// Anything else that is a single value, as written.
    Other(String),
    List(Vec<Node>),
    Table(BTreeMap<String, Node>),
}

impl Node {
    fn table(line: usize) -> Self {
        Self { line, value: Value::Table(BTreeMap::new()) }
    }

    pub fn get(&self, name: &str) -> Option<&Node> {
        match &self.value {
            Value::Table(all) => all.get(name),
            _ => None,
        }
    }

    /// The entries of a table in the order of the file.
    pub fn entries(&self) -> Vec<(&str, &Node)> {
        let Value::Table(all) = &self.value else { return Vec::new() };
        let mut all: Vec<_> = all.iter().map(|(name, node)| (name.as_str(), node)).collect();
        all.sort_by_key(|(_, node)| node.line);
        all
    }

    pub fn list(&self) -> &[Node] {
        match &self.value {
            Value::List(all) => all,
            _ => &[],
        }
    }

    /// The text of a string.
    pub fn text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }
}

pub struct Document {
    /// A table.
    pub root: Node,
    /// The line at which the file stops being TOML. What was before it is kept.
    pub error: Option<usize>,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        self.line += usize::from(c == '\n');
        Some(c)
    }

    fn take(&mut self, start: &str) -> bool {
        let found = self.rest().starts_with(start);
        if found {
            self.at += start.len();
        }
        found
    }

    /// Blanks, and with `lines` also comments and ends of lines.
    fn skip(&mut self, lines: bool) {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' => {}
                '\n' if lines => {}
                '#' if lines => {
                    self.at += self.rest().find('\n').unwrap_or(self.rest().len());
                    continue;
                }
                _ => break,
            }
            self.next();
        }
    }

    /// Nothing but a comment may follow on a line.
    fn end_of_line(&mut self) -> Option<()> {
        self.skip(false);
        if self.peek() == Some('#') {
            self.at += self.rest().find('\n').unwrap_or(self.rest().len());
        }
        matches!(self.next(), None | Some('\n')).then_some(())
    }

    fn escape(&mut self, out: &mut String) -> Option<()> {
        let sign = match self.next()? {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'e' => '\u{1b}',
            c @ ('"' | '\\') => c,
            c @ ('x' | 'u' | 'U') => {
                let digits = match c {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let code = self.rest().get(..digits)?;
                let sign = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
                self.at += digits;
                sign
            }
            // A backslash at the end of a line leaves out the blanks up to the next sign.
            c if c.is_whitespace() => {
                while self.peek().is_some_and(char::is_whitespace) {
                    self.next();
                }
                return Some(());
            }
            _ => return None,
        };
        out.push(sign);
        Some(())
    }

    /// A string in any of the four ways, from its first quote.
    fn string(&mut self) -> Option<String> {
        let quote = self.next()?;
        let three = if quote == '"' { "\"\"" } else { "''" };
        let long = self.take(three);
        // The end of a line right after the quotes is not part of it.
        if long {
            self.take("\r");
            if self.peek() == Some('\n') {
                self.next();
            }
        }
        let mut out = String::new();
        loop {
            match self.next()? {
                c if c == quote && !long => return Some(out),
                c if c == quote && self.take(three) => {
                    // Up to two quotes may stand before the end.
                    while self.peek() == Some(quote) {
                        out.push(quote);
                        self.next();
                    }
                    return Some(out);
                }
                '\n' if !long => return None,
                '\\' if quote == '"' => self.escape(&mut out)?,
                c => out.push(c),
            }
        }
    }

    /// `a`, `"a b"` or `a.b`.
    fn key(&mut self) -> Option<Vec<String>> {
        let mut parts = Vec::new();
        loop {
            self.skip(false);
            if matches!(self.peek()?, '"' | '\'') {
                parts.push(self.string()?);
            } else {
                let len = self.rest().find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(self.rest().len());
                if len == 0 {
                    return None;
                }
                parts.push(self.rest()[..len].to_owned());
                self.at += len;
            }
            self.skip(false);
            if !self.take(".") {
                return Some(parts);
            }
            if parts.len() > DEPTH {
                return None;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Node> {
        if depth > DEPTH {
            return None;
        }
        let line = self.line;
        let value = match self.peek()? {
            '"' | '\'' => Value::Text(self.string()?),
            '[' => {
                self.next();
                let mut all = Vec::new();
                loop {
                    self.skip(true);
                    if self.take("]") {
                        break Value::List(all);
                    }
                    all.push(self.value(depth + 1)?);
                    self.skip(true);
                    if !self.take(",") && self.peek() != Some(']') {
                        return None;
                    }
                }
            }
            '{' => {
                self.next();
                let mut table = Node::table(line);
                loop {
                    // Newer TOML lets an inline table go over lines.
                    self.skip(true);
                    if self.take("}") {
                        break table.value;
                    }
                    let key = self.key()?;
                    if !self.take("=") {
                        return None;
                    }
                    self.skip(false);
                    let value = self.value(depth + 1)?;
                    insert(&mut table, &key, value)?;
                    self.skip(true);
                    if !self.take(",") && self.peek() != Some('}') {
                        return None;
                    }
                }
            }
            _ => {
                let end = |from: &str| from.find([' ', '\t', '\r', '\n', '#', ',', ']', '}']).unwrap_or(from.len());
                let mut len = end(self.rest());
                // A date and a time may be written with a blank between them.
                let after = self.rest().get(len..).and_then(|r| r.strip_prefix(' '));
                if self.rest()[..len].matches('-').count() == 2
                    && let Some(time) = after.filter(|a| a.starts_with(|c: char| c.is_ascii_digit()) && a.get(2..3) == Some(":"))
                {
                    len += 1 + end(time);
                }
                if len == 0 {
                    return None;
                }
                let text = self.rest()[..len].to_owned();
                self.at += len;
                Value::Other(text)
            }
        };
        Some(Node { line, value })
    }
}

/// The table that a path leads to, made where there is none. In a list of tables, that is the last one.
fn walk<'a>(mut at: &'a mut Node, path: &[String], line: usize) -> Option<&'a mut Node> {
    for name in path {
        let Value::Table(all) = &mut at.value else { return None };
        at = all.entry(name.clone()).or_insert_with(|| Node::table(line));
        if matches!(at.value, Value::List(_)) {
            let Value::List(list) = &mut at.value else { return None };
            at = list.last_mut()?;
        }
    }
    Some(at)
}

fn insert(table: &mut Node, key: &[String], value: Node) -> Option<()> {
    let (last, before) = key.split_last()?;
    let Value::Table(all) = &mut walk(table, before, value.line)?.value else { return None };
    // A name must not be set twice.
    all.insert(last.clone(), value).is_none().then_some(())
}

fn document(reader: &mut Reader, root: &mut Node) -> Option<()> {
    let mut table: Vec<String> = Vec::new();
    loop {
        reader.skip(true);
        let line = reader.line;
        if reader.peek().is_none() {
            return Some(());
        }
        if reader.take("[[") {
            let path = reader.key()?;
            if !reader.take("]]") {
                return None;
            }
            let (last, before) = path.split_last()?;
            let Value::Table(all) = &mut walk(root, before, line)?.value else { return None };
            let list = all.entry(last.clone()).or_insert_with(|| Node { line, value: Value::List(Vec::new()) });
            let Value::List(list) = &mut list.value else { return None };
            list.push(Node::table(line));
            table = path;
        } else if reader.take("[") {
            table = reader.key()?;
            if !reader.take("]") {
                return None;
            }
            walk(root, &table, line)?;
        } else {
            let key = reader.key()?;
            if !reader.take("=") {
                return None;
            }
            reader.skip(false);
            let value = reader.value(0)?;
            insert(walk(root, &table, line)?, &key, value)?;
        }
        reader.end_of_line()?;
    }
}

pub fn read(text: &str) -> Document {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = Reader { text, at: 0, line: 1 };
    let mut root = Node::table(1);
    let done = document(&mut reader, &mut root);
    Document { root, error: done.is_none().then_some(reader.line) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One line for every value with its path.
    fn flat(node: &Node, path: &str, out: &mut Vec<String>) {
        match &node.value {
            Value::Text(t) => out.push(format!("{}:{path}={t}", node.line)),
            Value::Other(t) => out.push(format!("{}:{path}~{t}", node.line)),
            Value::List(all) => all.iter().enumerate().for_each(|(i, n)| flat(n, &format!("{path}[{i}]"), out)),
            Value::Table(all) => all.iter().for_each(|(k, n)| flat(n, &format!("{path}.{k}"), out)),
        }
    }

    fn told(text: &str) -> (Vec<String>, Option<usize>) {
        let document = read(text);
        let mut out = Vec::new();
        flat(&document.root, "", &mut out);
        (out, document.error)
    }

    #[test]
    fn keeps_strings_tables_and_lines() {
        let text = "a = 1 # no\n\"b c\".d = 'x # y'\n[t]\ns = \"\"\"\none \\\n   two\n\"\"\"\"\nl = '''\n'q''''\n[[h.e]]\nm = \"x\\u00e9\\n\"\n[[h.e.k]]\ni = { a = [1, # c\n 'z'], b.c = true }\n[[h.e.k]]\n[[h.e]]\n";
        let (all, error) = told(text);
        assert_eq!(error, None);
        let wanted = [
            "1:.a~1",
            "2:.b c.d=x # y",
            "13:.h.e[0].k[0].i.a[0]~1",
            "14:.h.e[0].k[0].i.a[1]=z",
            "14:.h.e[0].k[0].i.b.c~true",
            "11:.h.e[0].m=xé\n",
            "8:.t.l='q'",
            "4:.t.s=one two\n\"",
        ];
        assert_eq!(all, wanted);
        assert_eq!(told("d = 1979-05-27 07:32:00 # c").0, ["1:.d~1979-05-27 07:32:00"]);
    }

    #[test]
    fn stops_where_it_is_not_toml() {
        for (text, line) in [
            ("a = 1\nb\n", 2),
            ("a = \"open\n", 2),
            ("a = 1\na = 2\n", 2),
            ("[t\n", 1),
            ("a = [1 2]\n", 1),
            ("a = \"\\q\"\n", 1),
            ("a = 1 b = 2\n", 1),
        ] {
            assert_eq!(read(text).error, Some(line), "{text:?}");
        }
        assert_eq!(told("a = 1\n(").0, ["1:.a~1"]);
    }

    #[test]
    fn stands_hostile_files() {
        for part in ["[", "[[", "{", "a = [", "a = {b = ", "a.", "\"", "'''", "\"\"\"", "\\", "a = \"\\u", "é = é"] {
            let _ = read(&part.repeat(100_000));
            let _ = read(&format!("a = {}", part.repeat(1000)));
        }
        let text = "a = \"\"\"é\\U0001F600\"\"\"\n[[b.c]]\nd = { e = '😀' }\n";
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            let _ = read(&text[..end]);
        }
    }
}

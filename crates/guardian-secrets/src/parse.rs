//! The simple formats that more than one source reads.

/// `key = value` below `[section]`, as in INI files and the simple part of TOML.
pub struct Entry<'a> {
    pub line: usize,
    pub section: &'a str,
    pub key: &'a str,
    pub value: &'a str,
}

pub fn ini(text: &str) -> Vec<Entry<'_>> {
    let mut entries = Vec::new();
    let (mut section, mut indent_of_key) = ("", None);
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let indent = raw.len() - raw.trim_start().len();
        // A line indented further than its key continues the value.
        if line.is_empty() || line.starts_with(['#', ';']) || indent_of_key.is_some_and(|i| indent > i) {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            section = header.split(']').next().unwrap_or_default().trim();
            indent_of_key = None;
        } else if let Some((key, value)) = line.split_once(['=', ':']) {
            entries.push(Entry { line: n + 1, section, key: key.trim(), value: value.trim() });
            indent_of_key = Some(indent);
        }
    }
    entries
}

/// Without its quotes, and without what follows them.
pub fn unquote(value: &str) -> &str {
    ['"', '\''].iter().find_map(|&q| value.strip_prefix(q)?.split(q).next()).unwrap_or(value)
}

pub struct Assignment<'a> {
    pub line: usize,
    pub name: &'a str,
    pub value: String,
    pub exported: bool,
    /// In single quotes, so `$` means itself.
    pub literal: bool,
}

impl Assignment<'_> {
    /// Takes all or part of its value from a variable or a command.
    pub fn is_expanded(&self) -> bool {
        !self.literal
            && self
                .value
                .split('$')
                .skip(1)
                .any(|after| after.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '{' | '(')))
    }
}

/// `NAME=value` lines of shells and `.env` files. A quoted value may run over several lines.
/// In a shell a bare value ends at a space and more assignments may follow.
pub fn assignments(text: &str, shell: bool) -> Vec<Assignment<'_>> {
    let mut found = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((n, line)) = lines.next() {
        let mut rest = line.trim_start();
        // A key pasted without quotes: its lines must not be taken for names.
        if rest.starts_with("-----BEGIN") {
            lines.find(|(_, l)| l.trim_start().starts_with("-----END"));
            continue;
        }
        let exported = rest.strip_prefix("export ").map(|r| rest = r.trim_start()).is_some();
        while !rest.starts_with('#') {
            let Some((name, after)) = rest.split_once('=') else { break };
            let name = if shell { name } else { name.trim() };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
                break;
            }
            let after = if shell { after } else { after.trim_start() };
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            let value;
            (value, rest) = match quote {
                Some(q) => quoted(after.strip_prefix(q).unwrap_or_default(), q, &mut lines),
                None if shell => {
                    let (value, rest) = after.split_at(after.find(|c: char| c.is_whitespace() || c == ';').unwrap_or(after.len()));
                    (value.into(), rest)
                }
                None => (after.split(" #").next().unwrap_or_default().trim_end().into(), ""),
            };
            found.push(Assignment { line: n + 1, name, value, exported, literal: quote == Some('\'') });
            rest = rest.trim_start();
        }
    }
    found
}

/// The text up to the closing quote, and what follows it on that line.
fn quoted<'a>(first: &'a str, quote: char, lines: &mut impl Iterator<Item = (usize, &'a str)>) -> (String, &'a str) {
    let (mut value, mut line) = (String::new(), first);
    loop {
        let mut chars = line.char_indices();
        while let Some((at, c)) = chars.next() {
            if c == quote {
                return (value, line.get(at + 1..).unwrap_or_default());
            }
            match c {
                '\\' if quote == '"' => value.extend(chars.next().map(|(_, c)| c)),
                c => value.push(c),
            }
        }
        let Some((_, next)) = lines.next() else { return (value, "") };
        value.push('\n');
        line = next;
    }
}

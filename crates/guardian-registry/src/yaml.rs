//! The little of YAML that manifests need: keys with values, told apart by how far they are indented. It reads line by
//! line and passes over what is written in other ways.

#[derive(Debug, Clone, Copy)]
pub struct Line<'a> {
    /// Counted from 1.
    pub number: usize,
    /// Where the key or the value begins.
    pub indent: usize,
    /// Starts an entry of a list, with `-`.
    pub item: bool,
    /// Empty for a value on its own.
    pub key: &'a str,
    pub value: &'a str,
}

fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut before = b' ';
    for (at, b) in line.bytes().enumerate() {
        match b {
            _ if quote == Some(b) => quote = None,
            _ if quote.is_some() => {}
            b'"' | b'\'' => quote = Some(b),
            b'#' if before.is_ascii_whitespace() => return &line[..at],
            _ => {}
        }
        before = b;
    }
    line
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    ['"', '\''].iter().find_map(|&q| value.strip_prefix(q)?.strip_suffix(q)).unwrap_or(value)
}

pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.lines().enumerate().filter_map(|(at, line)| {
        let line = without_comment(line);
        let mut rest = line.trim_start();
        let item = rest == "-" || rest.starts_with("- ");
        if item {
            rest = rest[1..].trim_start();
        }
        let indent = line.len() - rest.len();
        let rest = rest.trim_end();
        if rest.is_empty() && !item {
            return None;
        }
        // A colon ends a key only before a space or at the end, so an address is a value.
        let colon = rest.match_indices(':').find(|(i, _)| rest[i + 1..].is_empty() || rest[i + 1..].starts_with(' ')).map(|c| c.0);
        let (key, value) = colon.map_or(("", rest), |i| (&rest[..i], &rest[i + 1..]));
        Some(Line { number: at + 1, indent, item, key: unquote(key), value: unquote(value) })
    })
}

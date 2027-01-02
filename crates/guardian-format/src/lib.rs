//! The settings files of the tools, read only as far as they are needed here. Text in, text out.

pub mod gitconfig;
pub mod jsonc;

/// Names and values in the order of the files, so that the last one of a name counts.
#[derive(Default)]
pub struct Settings(pub Vec<(String, String)>);

impl Settings {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    pub fn on(&self, name: &str) -> bool {
        self.get(name) == Some("true")
    }
}

/// Without the quotes around it.
pub fn unquote(text: &str) -> &str {
    let text = text.trim();
    ['"', '\''].iter().find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(text)
}

/// The places of a character that are not inside quotes.
fn outside(text: &str, wanted: char) -> impl Iterator<Item = usize> {
    let mut quote = None;
    text.char_indices().filter_map(move |(i, c)| {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == wanted => return Some(i),
            _ => {}
        }
        None
    })
}

/// The files of npm, and those of pnpm before version 11.
pub fn npmrc(text: &str) -> impl Iterator<Item = (String, String)> {
    let lines = text.lines().map(str::trim);
    // What follows a section belongs to it and not to npm.
    let lines = lines.take_while(|l| !(l.starts_with('[') && l.ends_with(']'))).filter(|l| !l.is_empty() && !l.starts_with(['#', ';']));
    lines.map(|line| {
        let (name, value) = line.split_once('=').unwrap_or((line, "true"));
        let (name, value) = (unquote(name), value.trim());
        let value = if value.starts_with(['"', '\'']) { unquote(value) } else { value.split(['#', ';']).next().unwrap_or_default().trim() };
        (name.strip_suffix("[]").unwrap_or(name).to_owned(), value.to_owned())
    })
}

/// TOML, with the names of tables in front: `install.minimumReleaseAge`. An array stays one value, for [`list`].
pub fn toml(text: &str) -> Settings {
    fn pair(all: &mut Settings, table: &str, name: &str, value: &str) {
        let name = name.split('.').map(unquote).collect::<Vec<_>>().join(".");
        let name = if table.is_empty() { name } else { format!("{table}.{name}") };
        match value.trim().strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
            Some(inner) => {
                let mut from = 0;
                for to in outside(inner, ',').chain([inner.len()]) {
                    if let Some((n, v)) = inner[from..to].split_once('=') {
                        pair(all, &name, n, v);
                    }
                    from = to + 1;
                }
            }
            None => all.0.push((name, unquote(value).to_owned())),
        }
    }
    /// How many more arrays are open after this text than before it.
    fn opened(text: &str) -> isize {
        outside(text, '[').count() as isize - outside(text, ']').count() as isize
    }
    let (mut all, mut table) = (Settings::default(), String::new());
    let mut lines = text.lines().map(|l| l[..outside(l, '#').next().unwrap_or(l.len())].trim());
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix('[') {
            table = name.trim_matches(['[', ']']).split('.').map(unquote).collect::<Vec<_>>().join(".");
            // One of a list of tables, which is not the table of that name.
            if name.starts_with('[') {
                table.push_str("[]");
            }
        } else if let Some((name, value)) = line.split_once('=') {
            let mut value = value.trim().to_owned();
            if value.starts_with('[') {
                let mut open = opened(&value);
                while open > 0
                    && let Some(next) = lines.next()
                {
                    open += opened(next);
                    value.push_str(next);
                }
            }
            pair(&mut all, &table, name, &value);
        }
    }
    all
}

/// The texts of a value that is an array, or else the value itself.
pub fn list(value: &str) -> Vec<&str> {
    let Some(inner) = value.strip_prefix('[') else { return vec![value] };
    let mut quote = None;
    let mut found = Vec::new();
    for (i, c) in inner.char_indices() {
        match quote {
            Some((q, from)) if c == q => {
                found.push(&inner[from..i]);
                quote = None;
            }
            None if c == '"' || c == '\'' => quote = Some((c, i + 1)),
            _ => {}
        }
    }
    found
}

/// A line of YAML without its comment.
fn uncommented_line(line: &str) -> &str {
    &line[..outside(line, '#').find(|i| *i == 0 || line[..*i].ends_with([' ', '\t'])).unwrap_or(line.len())]
}

/// The top level of a YAML file, which is where Yarn and pnpm keep most of what matters.
pub fn yaml(text: &str) -> Settings {
    let lines = text.lines().filter(|l| !l.starts_with([' ', '\t', '#', '-'])).map(uncommented_line);
    Settings(lines.filter_map(|l| l.split_once(':')).map(|(n, v)| (unquote(n).to_owned(), unquote(v).to_owned())).collect())
}

/// Every entry of a YAML file with the names it is nested in, as far as it is written in indented blocks. Lists are
/// left out.
pub fn yaml_tree(text: &str) -> Vec<(Vec<&str>, &str)> {
    let (mut all, mut open) = (Vec::new(), Vec::<(usize, &str)>::new());
    for line in text.lines().map(|l| uncommented_line(l).trim_end()) {
        let entry = line.trim_start_matches(' ');
        if entry.is_empty() || entry.starts_with('-') {
            continue;
        }
        let depth = line.len() - entry.len();
        let quoted = entry.chars().next().filter(|c| matches!(c, '"' | '\''));
        let pair = match quoted {
            // A name in quotes can have a colon in it.
            Some(q) => entry[1..].split_once(q).and_then(|(name, rest)| Some((name, rest.trim_start().strip_prefix(':')?))),
            None => entry.split_once(": ").or_else(|| Some((entry.strip_suffix(':')?, ""))),
        };
        let Some((name, value)) = pair else { continue };
        open.truncate(open.iter().take_while(|(d, _)| *d < depth).count());
        open.push((depth, name.trim()));
        all.push((open.iter().map(|(_, n)| *n).collect(), unquote(value)));
    }
    all
}

/// The INI files of pip, with names such as `global.trusted-host`. A value can go on over indented lines.
pub fn pip(text: &str) -> impl Iterator<Item = (String, String)> {
    let (mut all, mut section, mut open) = (Vec::<(String, String)>::new(), String::new(), false);
    for line in text.lines() {
        let part = line.trim();
        if part.is_empty() || part.starts_with(['#', ';']) {
            continue;
        }
        if open && line.starts_with([' ', '\t']) {
            if let Some((_, value)) = all.last_mut() {
                value.push('\n');
                value.push_str(part);
            }
        } else if let Some(name) = part.strip_prefix('[') {
            (section, open) = (name.trim_end_matches(']').to_owned(), false);
        } else if let Some((name, value)) = part.split_once(['=', ':']) {
            // pip takes all of these spellings.
            let name = name.trim().to_lowercase().replace('_', "-");
            all.push((format!("{section}.{}", name.trim_start_matches('-')), value.trim().to_owned()));
            open = true;
        }
    }
    all.into_iter()
}

/// XML without its comments.
pub fn xml(text: &str) -> String {
    let mut parts = text.split("<!--");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, p| all + p.split_once("-->").map_or("", |(_, after)| after))
}

/// The contents of every XML element with this name and without attributes. Not for elements inside their own kind.
pub fn elements<'a>(text: &'a str, name: &str) -> impl Iterator<Item = &'a str> + use<'a> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut rest = text;
    std::iter::from_fn(move || {
        let (_, after) = rest.split_once(&open)?;
        let (inside, after) = after.split_once(&close)?;
        rest = after;
        Some(inside.trim())
    })
}

/// The code of a Groovy or Kotlin script without its comments.
pub fn script(text: &str) -> String {
    let (mut code, mut quote, mut escaped, mut rest) = (String::new(), None, false, text);
    while let Some(c) = rest.chars().next() {
        let skip = match quote {
            None if rest.starts_with("//") => rest.find('\n').unwrap_or(rest.len()),
            None if rest.starts_with("/*") => rest.find("*/").map_or(rest.len(), |i| i + 2),
            _ => 0,
        };
        if skip > 0 {
            rest = &rest[skip..];
            continue;
        }
        match quote {
            Some(q) if c == '\n' || (c == q && !escaped) => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        escaped = !escaped && c == '\\' && quote.is_some();
        code.push(c);
        rest = &rest[c.len_utf8()..];
    }
    code
}

/// The server of an address, without user and password. `None` if that cannot be told for certain.
pub fn server(address: &str) -> Option<&str> {
    let rest = address.split_once("://").map_or(address, |(_, r)| r);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    // A password with one of these characters in it would look like the server.
    if !host.contains('@') && path.contains('@') {
        return None;
    }
    let host = host.rsplit('@').next()?;
    let (name, port) = match host.strip_prefix('[').and_then(|h| h.split_once(']')) {
        Some((name, port)) => (name, port.strip_prefix(':').unwrap_or(port)),
        None => host.split_once(':').unwrap_or((host, "")),
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c) || (host.starts_with('[') && c == ':');
    (!name.is_empty() && name.len() < 254 && name.chars().all(plain) && port.chars().all(|c| c.is_ascii_digit())).then_some(host)
}

/// The server, if an address leads there without encryption. What stays on this Mac doesn't count.
pub fn unencrypted(address: &str) -> Option<&str> {
    let scheme = address.get(..7)?;
    if !scheme.eq_ignore_ascii_case("http://") {
        return None;
    }
    let Some(host) = server(address) else { return Some("a server") };
    (!local(host)).then_some(host)
}

/// Whether a server, as [`server`] names it, is this Mac itself.
pub fn local(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    name.eq_ignore_ascii_case("localhost")
        || name.ends_with(".localhost")
        || name == "::1"
        || (name.starts_with("127.") && name.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// The files that the usual shells read as they start, in the home folder.
pub const PROFILES: [&str; 6] = [".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"];

/// The value of the last line of a shell profile that sets this variable, `export NAME=value` or without `export`,
/// without the quotes around it. The shell is not run, so a value that is built from others stays as it is written.
pub fn exported<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let lines = text.lines().map(|l| l.trim().strip_prefix("export ").unwrap_or(l.trim()));
    let value = lines.filter_map(|l| l.strip_prefix(name)?.strip_prefix('=')).next_back()?;
    Some(value.trim().trim_matches(['"', '\'']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files_of_the_tools() {
        let npm: Vec<_> = npmrc("a = 1 # no\n;b=2\n#c=3\nflag\nq=\"x;y\"\nlist[]=z\n[s]\na=2\n").collect();
        assert_eq!(npm, [("a", "1"), ("flag", "true"), ("q", "x;y"), ("list", "z")].map(|(n, v)| (n.to_owned(), v.to_owned())));
        let t = toml("top = 'a#b' # no\n[install]\nage = 1_000\n[[index]]\nurl = \"u\"\n[x]\ny = { z = \"1,2\", w = true }\n\"q\".r = 3\n");
        for (name, value) in
            [("top", "a#b"), ("install.age", "1_000"), ("index[].url", "u"), ("x.y.z", "1,2"), ("x.y.w", "true"), ("x.q.r", "3")]
        {
            assert_eq!(t.get(name), Some(value), "{name}");
        }
        let y = yaml("a: 1 # no\nb: 'x # y'\nc: d#e\nnested:\n  a: 2\n");
        assert_eq!((y.get("a"), y.get("b"), y.get("c")), (Some("1"), Some("x # y"), Some("d#e")));
        let p: Vec<_> = pip("[global]\n# no\nTrusted_Host =\n  a\n  b\n--timeout: 3\n").collect();
        assert_eq!(p, [("global.trusted-host", "\na\nb"), ("global.timeout", "3")].map(|(n, v)| (n.to_owned(), v.to_owned())));
    }

    #[test]
    fn reads_arrays_that_go_over_lines() {
        let t = toml("a = [ # no\n  \"x]\", # \"no\"\n  'y',\n]\nb = [[1], [2]]\nc = 3\nd = [\"open\"\n");
        assert_eq!(t.get("a").map(list), Some(vec!["x]", "y"]));
        assert_eq!((t.get("b"), t.get("c")), (Some("[[1], [2]]"), Some("3")));
        assert_eq!(list("one"), ["one"]);
        assert!(list("[").is_empty() && list("[\"open").is_empty());
    }

    #[test]
    fn keeps_what_yaml_entries_are_nested_in() {
        let text = "a: 1\n# no\nb:\n  'http://x/': # why\n    c: \"d\"\n  - list\n  e: f: g\nh:\n";
        let expected: [(&[&str], &str); 6] =
            [(&["a"], "1"), (&["b"], ""), (&["b", "http://x/"], ""), (&["b", "http://x/", "c"], "d"), (&["b", "e"], "f: g"), (&["h"], "")];
        assert_eq!(yaml_tree(text).iter().map(|(n, v)| (n.as_slice(), *v)).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn leaves_out_comments() {
        assert_eq!(xml("a<!-- b -->c<!-- d"), "ac");
        assert_eq!(elements("<a> 1 </a><b/><a>2</a><a>", "a").collect::<Vec<_>>(), ["1", "2"]);
        assert_eq!(script("a '//' /* b */ \"\\\"//\" // c\nd"), "a '//'  \"\\\"//\" \nd");
    }

    #[test]
    fn reads_what_a_shell_profile_sets() {
        let text = "# export A=1\nexport A='x'\n  B=\"y z\"\nexport AB=2\nA=3 # why\n";
        assert_eq!((exported(text, "A"), exported(text, "B"), exported(text, "C")), (Some("3 # why"), Some("y z"), None));
        for host in ["localhost:8", "a.localhost", "127.0.0.1", "[::1]:4"] {
            assert!(local(host), "{host}");
        }
        for host in ["a.test:8", "127.evil.test", "[fe80::1]", "localhost.test"] {
            assert!(!local(host), "{host}");
        }
    }

    #[test]
    fn names_a_server_without_its_password() {
        for (address, wanted) in [
            ("https://u:p@a.test:8/x", Some("a.test:8")),
            ("a.test", Some("a.test")),
            ("http://[::1]:4/", Some("[::1]:4")),
            ("https://u:pa/ss@a.test", None),
            ("https://to#ken@a.test", None),
            ("https://${HOST}/", None),
            ("file:///x", None),
        ] {
            assert_eq!(server(address), wanted, "{address}");
        }
        for local in ["https://a.test", "http://localhost:4873/", "http://127.0.0.1:1", "http://[::1]:4", "HTTP://x.localhost"] {
            assert_eq!(unencrypted(local), None, "{local}");
        }
        assert_eq!(unencrypted("HTTP://127.evil.test/"), Some("127.evil.test"));
        assert_eq!(unencrypted("http://${HOST}"), Some("a server"));
    }
}

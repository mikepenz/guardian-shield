//! A command line, cut into its commands as far as it takes to tell what runs. Nothing is expanded or run.

/// How deep commands in commands are followed.
const DEPTH: usize = 6;

/// One command with its words.
#[derive(Debug, Default, PartialEq)]
pub struct Simple {
    /// Without quotes. A substitution stays as it is written.
    pub words: Vec<String>,
    /// Files that output is written to.
    pub writes: Vec<String>,
    /// What stands in `$(…)`, backticks and `<(…)`.
    pub substitutions: Vec<String>,
}

/// Commands of which each reads what the one before it writes.
pub type Pipeline = Vec<Simple>;

/// A word as it can be written in a command line.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./=:@%+,~$".contains(c);
    if !word.is_empty() && word.chars().all(plain) { word.to_owned() } else { format!("'{}'", word.replace('\'', "'\\''")) }
}

#[derive(Default)]
struct Parser {
    pipelines: Vec<Pipeline>,
    pipeline: Pipeline,
    simple: Simple,
    word: String,
    /// There is a word, which can be empty, as `''` is.
    open: bool,
    /// The next word is a file that is written.
    write: bool,
    /// A `|` was the last thing, after which the line can end.
    piped: bool,
}

impl Parser {
    fn end_word(&mut self) {
        if std::mem::take(&mut self.open) {
            let word = std::mem::take(&mut self.word);
            if std::mem::take(&mut self.write) { self.simple.writes.push(word) } else { self.simple.words.push(word) }
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        self.write = false;
        let simple = std::mem::take(&mut self.simple);
        if simple != Simple::default() {
            self.pipeline.push(simple);
        }
    }

    fn end_pipeline(&mut self) {
        self.piped = false;
        self.end_command();
        if !self.pipeline.is_empty() {
            self.pipelines.push(std::mem::take(&mut self.pipeline));
        }
    }

    fn push(&mut self, text: &str) {
        self.word.push_str(text);
        self.open = true;
        self.piped = false;
    }
}

/// Where the parenthesis that opens before `from` closes, or the end.
fn closing(text: &[u8], from: usize) -> usize {
    let (mut depth, mut quote, mut at) = (1, None, from);
    while at < text.len() {
        match (quote, text[at]) {
            (_, b'\\') if quote != Some(b'\'') => at += 1,
            (Some(q), c) if c == q => quote = None,
            (None, c @ (b'"' | b'\'')) => quote = Some(c),
            (None, b'(') => depth += 1,
            (None, b')') => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
        at += 1;
    }
    text.len()
}

/// The end of a substitution that starts at `at`, and what is inside it.
fn substitution(text: &str, at: usize) -> Option<(usize, &str)> {
    let rest = &text[at..];
    let inside = |from: usize| {
        let end = closing(text.as_bytes(), from);
        ((end + 1).min(text.len()), &text[from..end])
    };
    if rest.starts_with("$(") || rest.starts_with("<(") {
        Some(inside(at + 2))
    } else if let Some(after) = rest.strip_prefix('`') {
        let end = after.find('`').map_or(text.len(), |n| at + 1 + n);
        Some(((end + 1).min(text.len()), &text[at + 1..end]))
    } else {
        None
    }
}

pub fn parse(text: &str) -> Vec<Pipeline> {
    let bytes = text.as_bytes();
    let mut p = Parser::default();
    let (mut at, mut quote) = (0, None);
    while at < bytes.len() {
        let byte = bytes[at];
        let next = bytes.get(at + 1).copied();
        let char = text[at..].chars().next().unwrap_or_default();
        if quote != Some(b'\'')
            && (byte != b'<' || quote.is_none())
            && let Some((end, inside)) = substitution(text, at)
        {
            p.simple.substitutions.push(inside.to_owned());
            p.push(&text[at..end]);
            at = end;
            continue;
        }
        at += char.len_utf8();
        match quote {
            Some(q) if byte == q => quote = None,
            Some(b'"') if byte == b'\\' && next.is_some_and(|n| b"\"\\$`\n".contains(&n)) => {
                if next != Some(b'\n') {
                    p.push(&text[at..=at]);
                }
                at += 1;
            }
            Some(_) => p.push(&text[at - char.len_utf8()..at]),
            None => match byte {
                b'"' | b'\'' => {
                    quote = Some(byte);
                    p.open = true;
                    p.piped = false;
                }
                b'\\' => {
                    if let Some(escaped) = text[at..].chars().next() {
                        if escaped != '\n' {
                            p.push(&text[at..at + escaped.len_utf8()]);
                        }
                        at += escaped.len_utf8();
                    }
                }
                b'#' if !p.open => {
                    at = text[at..].find('\n').map_or(text.len(), |n| at + n);
                }
                b' ' | b'\t' | b'\r' => p.end_word(),
                b'|' if next == Some(b'|') => {
                    p.end_pipeline();
                    at += 1;
                }
                b'|' => {
                    p.end_command();
                    at += usize::from(next == Some(b'&'));
                    p.piped = true;
                }
                // `2>&1` and `>&2` lead from one stream to another, not to a file.
                b'&' if p.write => {}
                b'&' if next == Some(b'>') => {}
                b'\n' if p.piped && !p.open => {}
                b';' | b'&' | b'\n' | b'(' | b')' => p.end_pipeline(),
                b'>' => {
                    // A number before it says which stream.
                    if p.word.chars().all(|c| c.is_ascii_digit()) {
                        p.word.clear();
                        p.open = false;
                    }
                    p.end_word();
                    at += usize::from(next == Some(b'>'));
                    if bytes.get(at) == Some(&b'&') && bytes.get(at + 1).is_some_and(|b| b.is_ascii_digit() || *b == b'-') {
                        at += 2;
                    } else {
                        p.write = true;
                    }
                }
                b'<' => p.end_word(),
                _ => p.push(&text[at - char.len_utf8()..at]),
            },
        }
    }
    p.end_pipeline();
    p.pipelines
}

/// Programs that run what they are given as a program of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    /// A shell, which takes more commands.
    Shell,
    /// An interpreter of another language.
    Code,
}

/// How a command is started.
#[derive(Debug, Default)]
pub struct Call<'a> {
    /// The program as it is written.
    pub program: &'a str,
    /// Its name without folders and version, such as `python` for `/usr/bin/python3.12`.
    pub name: &'a str,
    /// Set for interpreters.
    pub reads: Option<Reads>,
    /// Code that stands in the command itself.
    pub inline: Vec<&'a str>,
    /// Files that are run as code.
    pub scripts: Vec<&'a str>,
    /// The program to run comes from the input.
    pub from_input: bool,
    /// What follows the program.
    pub args: &'a [String],
}

/// Words before the program that is run. What follows their flags is the program.
const BEFORE: &[&str] = &["sudo", "doas", "env", "nohup", "exec", "time", "nice", "command", "builtin", "caffeinate", "xargs"];
const KEYWORDS: &[&str] = &["if", "then", "else", "elif", "while", "until", "do", "!", "{"];

/// Whether a word sets a variable for the command.
fn assignment(word: &str) -> bool {
    let name = word.split_once('=').map(|(name, _)| name);
    name.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

fn name(program: &str) -> &str {
    let name = program.rsplit('/').next().unwrap_or(program);
    // Only of interpreters, as `base64` is a name of its own.
    let version = |rest: &&str| rest.chars().all(|c| c.is_ascii_digit() || c == '.');
    ["python", "ruby", "perl", "php", "node"].into_iter().find(|i| name.strip_prefix(i).filter(version).is_some()).unwrap_or(name)
}

pub fn call(simple: &Simple) -> Option<Call<'_>> {
    let mut words = simple.words.as_slice();
    let mut wrapped = false;
    let program = loop {
        let (first, rest) = words.split_first()?;
        words = rest;
        if KEYWORDS.contains(&first.as_str()) || assignment(first) || (wrapped && first.starts_with('-')) {
            continue;
        }
        if BEFORE.contains(&name(first)) {
            wrapped = true;
            continue;
        }
        break first.as_str();
    };
    let name = name(program);
    let mut call = Call { program, name, args: words, ..Call::default() };
    let shell = matches!(name, "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish");
    // The flags with which code follows as an argument.
    let inline: &[&str] = match name {
        "python" => &["-c"],
        "node" | "nodejs" | "bun" | "deno" => &["-e", "--eval", "-p", "--print"],
        "ruby" | "perl" => &["-e", "-E"],
        "php" => &["-r"],
        "osascript" => &["-e"],
        "source" | "." => {
            call.reads = Some(Reads::Shell);
            call.scripts.extend(words.first().map(String::as_str));
            return Some(call);
        }
        _ if shell => &[],
        _ => return Some(call),
    };
    call.reads = Some(if shell { Reads::Shell } else { Reads::Code });
    let mut words = words.iter().map(String::as_str);
    while let Some(word) = words.next() {
        let one_dash = word.starts_with('-') && !word.starts_with("--");
        if inline.contains(&word) || (shell && one_dash && word.contains('c')) {
            call.inline.extend(words.next());
            // osascript takes several.
            if name != "osascript" {
                return Some(call);
            }
        } else if matches!(name, "node" | "nodejs" | "bun" | "deno") && matches!(word, "-r" | "--require" | "--import") {
            call.scripts.extend(words.next());
        } else if let Some(preload) = word.strip_prefix("--require=").or_else(|| word.strip_prefix("--import=")) {
            call.scripts.push(preload);
        } else if word == "-m" && name == "python" {
            return Some(call);
        } else if word == "-" || (shell && one_dash && word.contains('s')) {
            call.from_input = true;
            return Some(call);
        } else if matches!(word, "-W" | "-X" | "-o") {
            words.next();
        } else if !word.starts_with('-') {
            // `deno run x` and `bun run x`.
            if word == "run" && matches!(name, "deno" | "bun") {
                continue;
            }
            call.scripts.push(word);
            return Some(call);
        }
    }
    call.from_input = call.inline.is_empty() && call.scripts.is_empty();
    Some(call)
}

/// Every pipeline of a command, with those inside substitutions and code given to a shell.
pub fn all(text: &str) -> Vec<Pipeline> {
    let mut all = Vec::new();
    deeper(parse(text), 0, &mut all);
    all
}

/// The same for commands that are cut already, such as a program with its arguments.
pub fn within(pipelines: Vec<Pipeline>) -> Vec<Pipeline> {
    let mut all = Vec::new();
    deeper(pipelines, 0, &mut all);
    all
}

fn deeper(pipelines: Vec<Pipeline>, depth: usize, all: &mut Vec<Pipeline>) {
    for pipeline in pipelines {
        if depth < DEPTH {
            for simple in &pipeline {
                let mut inner: Vec<String> = simple.substitutions.clone();
                if let Some(call) = call(simple) {
                    match (call.reads, call.name) {
                        (Some(Reads::Shell), _) => inner.extend(call.inline.iter().map(|c| (*c).to_owned())),
                        // AppleScript hands a text to a shell.
                        (_, "osascript") => inner.extend(call.inline.iter().filter_map(|c| shell_of(c))),
                        _ if call.name == "eval" => inner.push(call.args.join(" ")),
                        _ => {}
                    }
                }
                inner.iter().for_each(|text| deeper(parse(text), depth + 1, all));
            }
        }
        all.push(pipeline);
    }
}

/// The command of AppleScript's `do shell script "…"`.
fn shell_of(script: &str) -> Option<String> {
    let (_, after) = script.split_once("do shell script")?;
    let (_, quoted) = after.split_once('"')?;
    let (mut out, mut chars) = (String::new(), quoted.chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Vec<Vec<String>>> {
        parse(text).into_iter().map(|p| p.into_iter().map(|s| s.words).collect()).collect()
    }

    #[test]
    fn cuts_commands_and_words() {
        assert_eq!(
            words("a 'b c' \"d \\\" e\" f\\ g | h; i && j # k | l\nm"),
            [vec![vec!["a", "b c", "d \" e", "f g"], vec!["h"]], vec![vec!["i"]], vec![vec!["j"]], vec![vec!["m"]]]
        );
        assert_eq!(words("a |\n b &&\n c"), [vec![vec!["a"], vec!["b"]], vec![vec!["c"]]]);
        let all = parse("x 2>&1 >/tmp/o >> log a#b '' $(y | z) `w` <(v) \"q $(r)\"");
        assert_eq!(all[0][0].words, ["x", "a#b", "", "$(y | z)", "`w`", "<(v)", "q $(r)"]);
        assert_eq!(all[0][0].writes, ["/tmp/o", "log"]);
        assert_eq!(all[0][0].substitutions, ["y | z", "w", "v", "r"]);
    }

    #[test]
    fn tells_how_a_program_is_started() {
        let call_of = |text: &str| {
            let simple = parse(text).remove(0).remove(0);
            let call = call(&simple).unwrap();
            (call.name.to_owned(), call.inline.join(","), call.scripts.join(","), call.from_input)
        };
        let is = |name: &str, inline: &str, scripts: &str, input: bool| (name.to_owned(), inline.to_owned(), scripts.to_owned(), input);
        for (text, wanted) in [
            ("sudo -E A=1 env B=2 /bin/bash -lc 'x y'", is("bash", "x y", "", false)),
            ("sh -s -- a", is("sh", "", "", true)),
            ("sh", is("sh", "", "", true)),
            ("bash run.sh -c no", is("bash", "", "run.sh", false)),
            ("python3.12 -m json.tool", is("python", "", "", false)),
            ("/usr/bin/python3 -", is("python", "", "", true)),
            ("node -r ./a.js --require=./b.js c.js d", is("node", "", "./a.js,./b.js,c.js", false)),
            (". ./env.sh", is(".", "", "./env.sh", false)),
            ("make all", is("make", "", "", false)),
            ("base64 -d", is("base64", "", "", false)),
        ] {
            assert_eq!(call_of(text), wanted, "{text}");
        }
    }

    #[test]
    fn follows_commands_in_commands() {
        let found = all("sh -c 'eval \"$(a)\"'; osascript -e 'do shell script \"b | \\\"c\\\"\"'");
        let programs: Vec<&str> = found.iter().flatten().filter_map(|s| s.words.first().map(String::as_str)).collect();
        for wanted in ["a", "eval", "sh", "b", "c", "osascript"] {
            assert!(programs.contains(&wanted), "{wanted}: {programs:?}");
        }
    }

    #[test]
    fn stands_hostile_commands() {
        for part in ["$(", "`", "'", "\"", "\\", "<(", "(", ">", "2>&", "é", "$(<(`"] {
            let _ = all(&part.repeat(10_000));
            let _ = all(&format!("sh -c {}", quoted(&part.repeat(100))));
        }
        let text = "a \"b $(c 'd') é\\\"` >&2 <( \u{1f600}";
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            let _ = all(&text[..end]);
        }
    }
}

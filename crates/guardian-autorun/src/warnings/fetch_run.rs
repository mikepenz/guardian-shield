//! Something is downloaded, or decoded, and then run without anyone seeing it.

use super::Seen;
use crate::{
    runs::{Content, Run},
    shell::{self, Call, Pipeline, Simple},
};

const DOWNLOADED: &str = "Downloads something and runs it.";
const DECODED: &str = "Decodes hidden text and runs it.";

pub fn look(seen: &Seen) -> Option<&'static str> {
    of(seen.commands).or_else(|| seen.runs.iter().filter(|r| r.run).find_map(in_file))
}

/// What the commands of a file do. A shell script is read as a whole, any other file line by line.
fn in_file(run: &Run) -> Option<&'static str> {
    let text = match &run.content {
        Content::File { bytes, .. } if !bytes.contains(&0) => String::from_utf8_lossy(bytes),
        Content::Script(text) => return of(&shell::all(text)),
        _ => return None,
    };
    let shebang = text.lines().next().is_some_and(|l| l.starts_with("#!") && l.contains("sh"));
    let named = run.path.extension().is_none_or(|e| ["sh", "bash", "zsh", "command"].iter().any(|s| e.eq_ignore_ascii_case(s)));
    if shebang || named || run.by_shell {
        return of(&shell::all(&text));
    }
    text.lines().map(str::trim).filter(|l| !["#", "//", "*", "/*"].iter().any(|c| l.starts_with(c))).find_map(|line| {
        // A line of another language hands a command to a shell as a text.
        let hands_over = ["exec", "spawn", "system", "popen"].iter().any(|w| line.contains(w));
        of(&shell::all(line)).or_else(|| hands_over.then(|| quoted(line).find_map(|text| of(&shell::all(text))))?)
    })
}

/// The texts in quotes of a line of code.
fn quoted(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let from = rest.find(['"', '\'', '`'])?;
        let quote = rest[from..].chars().next()?;
        let inside = &rest[from + 1..];
        let to = inside.find(quote).unwrap_or(inside.len());
        rest = inside.get(to + 1..).unwrap_or_default();
        Some(&inside[..to])
    })
}

fn downloads(call: &Call) -> bool {
    matches!(call.name, "curl" | "wget" | "fetch" | "http" | "https" | "xh")
}

fn decodes(call: &Call) -> bool {
    let has = |wanted: &[&str]| call.args.iter().any(|a| wanted.contains(&a.as_str()));
    match call.name {
        "base64" => has(&["-d", "-D", "--decode"]),
        "xxd" => has(&["-r"]),
        "openssl" => has(&["-d"]),
        _ => false,
    }
}

/// Why what this command writes must not be run.
fn source(simple: &Simple) -> Option<&'static str> {
    let call = shell::call(simple)?;
    if downloads(&call) { Some(DOWNLOADED) } else { decodes(&call).then_some(DECODED) }
}

fn of(commands: &[Pipeline]) -> Option<&'static str> {
    commands
        .iter()
        .find_map(|p| piped(p).or_else(|| p.iter().find_map(|s| substituted(s).or_else(|| in_code(s)))))
        .or_else(|| saved(commands))
}

/// `curl … | sh`
fn piped(pipeline: &Pipeline) -> Option<&'static str> {
    let mut from = None;
    for simple in pipeline {
        if let Some(reason) = from
            && shell::call(simple).is_some_and(|c| c.reads.is_some() && c.from_input)
        {
            return Some(reason);
        }
        from = from.or_else(|| source(simple));
    }
    None
}

/// `eval "$(curl …)"`, `sh -c "$(curl …)"`, `bash <(curl …)` and `$(curl …)` as the command.
fn substituted(simple: &Simple) -> Option<&'static str> {
    let call = shell::call(simple)?;
    let eval = call.name == "eval";
    let code: Vec<&str> = match eval {
        true => call.args.iter().map(String::as_str).collect(),
        false => call.inline.iter().chain(&call.scripts).copied().chain([call.program]).collect(),
    };
    code.into_iter()
        .filter(|word| ["$(", "<(", "`"].iter().any(|start| word.starts_with(start)))
        .find_map(|word| shell::all(word).iter().flatten().find_map(source))
}

/// Code given to an interpreter that fetches from the net and runs what it gets.
fn in_code(simple: &Simple) -> Option<&'static str> {
    const FETCHES: &[&str] = &["http://", "https://", "require('http", "require(\"http", "urllib", "fetch(", "Net::HTTP"];
    const RUNS: &[&str] = &["eval", "Function(", "exec", "spawn", "child_process", "system(", "do shell script"];
    let call = shell::call(simple).filter(|c| c.reads == Some(shell::Reads::Code))?;
    let has = |code: &str, all: &[&str]| all.iter().any(|w| code.contains(w));
    call.inline.iter().any(|code| has(code, FETCHES) && has(code, RUNS)).then_some(DOWNLOADED)
}

/// `curl -o x …` and then running `x`.
fn saved(commands: &[Pipeline]) -> Option<&'static str> {
    let plain = |file: &str| file.strip_prefix("./").unwrap_or(file).to_owned();
    let mut files: Vec<String> = Vec::new();
    for simple in commands.iter().flatten() {
        let Some(call) = shell::call(simple) else { continue };
        let runs = std::iter::once(call.program).chain(call.scripts.iter().copied());
        if runs.into_iter().any(|word| files.contains(&plain(word))) {
            return Some(DOWNLOADED);
        }
        if !downloads(&call) {
            continue;
        }
        files.extend(simple.writes.iter().map(|f| plain(f)));
        let mut args = call.args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-o" | "--output" | "--output-document" => files.extend(args.next().map(|f| plain(f))),
                "-O" if call.name == "wget" => files.extend(args.next().map(|f| plain(f))),
                // curl takes the name from the address.
                "-O" | "--remote-name" => {
                    let last = call.args.iter().find(|a| a.contains("://")).and_then(|a| a.rsplit('/').next());
                    files.extend(last.map(plain));
                }
                _ => {}
            }
        }
        files.retain(|f| !f.is_empty() && f != "-" && f != "/dev/null");
    }
    None
}

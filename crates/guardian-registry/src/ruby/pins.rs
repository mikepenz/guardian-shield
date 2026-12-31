//! What a `Gemfile` leaves open. A `.gemspec` states ranges for others, so it is not read.

use crate::pins::{Open, is_commit};

pub(super) fn declares(name: &str) -> bool {
    matches!(name, "Gemfile" | "gems.rb") || name.ends_with(".gemfile")
}

/// The arguments of a call, cut at the commas that are not inside a string or brackets.
fn arguments(text: &str) -> Vec<&str> {
    let (mut all, mut from, mut depth, mut quote) = (Vec::new(), 0, 0i32, None);
    for (at, b) in text.bytes().enumerate() {
        match b {
            _ if quote == Some(b) => quote = None,
            _ if quote.is_some() => {}
            b'"' | b'\'' => quote = Some(b),
            b'[' | b'{' | b'(' => depth += 1,
            b']' | b'}' | b')' => depth -= 1,
            b',' if depth <= 0 => {
                all.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    all.push(&text[from..]);
    all.into_iter().map(str::trim).filter(|a| !a.is_empty()).collect()
}

fn literal(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    text[1..].strip_suffix(quote)
}

/// `key: value` or `:key => value`.
fn option(argument: &str) -> Option<(&str, &str)> {
    if let Some(rest) = argument.strip_prefix(':') {
        let (key, value) = rest.split_once("=>")?;
        return Some((key.trim(), value.trim()));
    }
    let (key, value) = argument.split_once(':')?;
    key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_').then(|| (key, value.trim()))
}

/// What a line says without its comment.
fn code(line: &str) -> &str {
    let mut quote = None;
    for (at, b) in line.bytes().enumerate() {
        match b {
            _ if quote == Some(b) => quote = None,
            _ if quote.is_some() => {}
            b'"' | b'\'' => quote = Some(b),
            b'#' => return line[..at].trim(),
            _ => {}
        }
    }
    line.trim()
}

/// How a source of the gems after it is written, and whether it is pinned to a commit.
fn source<'a>(options: &[(&str, &'a str)]) -> Option<Option<(&'static str, &'a str)>> {
    let get = |key: &str| options.iter().find(|o| o.0 == key).map(|o| literal(o.1).unwrap_or(o.1));
    get("git").or_else(|| get("github"))?;
    if get("ref").is_some_and(is_commit) {
        return Some(None);
    }
    Some(Some(["ref", "tag", "branch"].into_iter().find_map(|k| Some((k, get(k)?))).unwrap_or(("branch", "default"))))
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    // The blocks that are open, and whether each says where its gems come from.
    let mut blocks: Vec<bool> = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((at, line)) = lines.next() {
        let mut call = code(line).to_owned();
        while call.ends_with(',') {
            let Some((_, more)) = lines.next() else { break };
            call.push(' ');
            call.push_str(code(more));
        }
        if call == "end" {
            blocks.pop();
            continue;
        }
        let word = call.split([' ', '(']).next().unwrap_or_default().to_owned();
        let opens = matches!(word.as_str(), "if" | "unless" | "case" | "begin" | "def" | "while")
            || call.ends_with(" do")
            || call.contains(" do |");
        let after = call[word.len()..].trim().trim_end_matches(" do").trim();
        // A condition after the call is no argument.
        let after = [" if ", " unless "].iter().fold(after, |a, word| a.split(word).next().unwrap_or(a)).trim();
        let after = after.strip_prefix('(').and_then(|a| a.strip_suffix(')')).unwrap_or(after);
        let all = arguments(after);
        let mut from_source = false;
        if matches!(word.as_str(), "git" | "github" | "path") && opens {
            from_source = true;
            let mut options: Vec<(&str, &str)> = all.iter().filter_map(|a| option(a)).collect();
            options.push(("git", all.first().copied().unwrap_or_default()));
            if word != "path"
                && let Some(Some((kind, reference))) = source(&options)
            {
                let name = all.first().copied().unwrap_or_default();
                found.push(Open::new(at + 1, literal(name).unwrap_or(name), format!("git {kind} {reference}")));
            }
        } else if word == "gem"
            && !blocks.contains(&true)
            && let Some(name) = all.first().and_then(|a| literal(a))
        {
            let rest = &all[1..];
            let options: Vec<(&str, &str)> = rest.iter().filter_map(|a| option(a)).collect();
            if let Some(git) = source(&options) {
                if let Some((kind, reference)) = git {
                    found.push(Open::new(at + 1, name, format!("git {kind} {reference}")));
                }
            } else if !options.iter().any(|o| o.0 == "path") {
                let plain: Vec<&str> = rest.iter().filter(|a| option(a).is_none()).copied().collect();
                let versions: Vec<&str> = plain.iter().filter_map(|a| literal(a)).collect();
                // A version from a variable is written elsewhere.
                let elsewhere = versions.len() < plain.len();
                let exact = matches!(versions[..], [v] if v.trim_start_matches('=').trim_start().starts_with(|c: char| c.is_ascii_digit()));
                if !elsewhere && !exact {
                    let spec = if versions.is_empty() { "any version".to_owned() } else { versions.join(", ") };
                    found.push(Open::new(at + 1, name, spec));
                }
            }
        }
        if opens {
            blocks.push(from_source);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gem_needs_one_version_or_a_commit() {
        let sha = "0123456789012345678901234567890123456789";
        let text = format!(
            r#"source "https://rubygems.org"
ruby ">= 3.0"
gemspec
gem "a", "1.2.3"
gem 'b', '= 1.0', require: false # "quoted"
gem "c"
gem "d", "~> 7.0", group: [:test, :development]
gem "e", ">= 1", "< 2"
gem "f", path: "vendor/f"
gem "g", git: "https://example.org/g", ref: "{sha}"
gem "h", github: "o/h",
  branch: "main"
gem "i", VERSION
git "https://example.org/j", tag: "v1" do
  gem "j"
end
git "https://example.org/k", ref: "{sha}" do
  gem "k"
end
group :test do
  gem "l" if ENV["X"]
end
gem("m", :git => "https://example.org/m")
"#
        );
        let found: Vec<(usize, String, String)> = unpinned(&text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(
            found,
            [
                open(6, "c", "any version"),
                open(7, "d", "~> 7.0"),
                open(8, "e", ">= 1, < 2"),
                open(11, "h", "git branch main"),
                open(14, "https://example.org/j", "git tag v1"),
                open(21, "l", "any version"),
                open(23, "m", "git branch default"),
            ]
        );
    }
}

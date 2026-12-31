//! What `mix.exs` and `rebar.config` leave open: ranges such as `~> 1.0`, a package without a version, and Git
//! repositories without a full commit.

use crate::pins::{Open, is_commit, is_exact_semver, line_of};

pub(super) fn declares(name: &str) -> bool {
    matches!(name, "mix.exs" | "rebar.config")
}

pub(super) fn unpinned(path: &str, text: &str) -> Vec<Open> {
    if path.ends_with(".exs") { mix(text) } else { rebar(text) }
}

/// The entries of a tuple or list, from after its opening bracket to the one that closes it.
fn entries(text: &str) -> Vec<&str> {
    let (mut all, mut from, mut depth, mut string) = (Vec::new(), 0, 0, false);
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'"' => string = !string,
            _ if string => {}
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' if depth == 0 => {
                all.push(&text[from..at]);
                break;
            }
            b'}' | b']' | b')' => depth -= 1,
            b',' if depth == 0 => {
                all.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    all.into_iter().map(str::trim).filter(|e| !e.is_empty()).collect()
}

fn literal(text: &str) -> Option<&str> {
    text.strip_prefix("<<\"").and_then(|t| t.strip_suffix("\">>")).or_else(|| text.strip_prefix('"')?.strip_suffix('"'))
}

fn is_exact(requirement: &str) -> bool {
    is_exact_semver(requirement.trim().trim_start_matches("==").trim_start())
}

fn mix(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    for (at, mark) in text.match_indices("{:") {
        let line = line_of(text, &text[at..]);
        if text[..at].rsplit('\n').next().is_some_and(|before| before.trim_start().starts_with('#')) {
            continue;
        }
        let parts = entries(&text[at + mark.len()..]);
        let Some((name, rest)) = parts.split_first() else { continue };
        let option = |key: &str| rest.iter().find_map(|r| r.strip_prefix(key)).map(str::trim);
        if option("path:").is_some() || option("in_umbrella:").is_some() {
            continue;
        }
        if option("git:").or_else(|| option("github:")).is_some() {
            let reference = ["ref:", "tag:", "branch:"].iter().find_map(|k| Some((k.trim_end_matches(':'), literal(option(k)?)?)));
            match reference {
                Some(("ref", commit)) if is_commit(commit) => {}
                Some((kind, value)) => found.push(Open::new(line, *name, format!("git {kind} {value}"))),
                None => found.push(Open::new(line, *name, "git default branch")),
            }
        } else if let Some(requirement) = rest.first().and_then(|r| literal(r))
            // Other tuples in the file hold other strings.
            && requirement.starts_with(|c: char| c.is_ascii_digit() || "~<>=!".contains(c))
            && !is_exact(requirement)
        {
            found.push(Open::new(line, *name, requirement));
        }
    }
    found
}

fn rebar(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    for (at, mark) in text.match_indices("{deps,") {
        let Some(list) = text[at + mark.len()..].trim_start().strip_prefix('[') else { continue };
        for dependency in entries(list).into_iter().map(|d| d.trim_start_matches(|c| c == '%' || c == ' ')) {
            let line = line_of(text, dependency);
            let Some(tuple) = dependency.strip_prefix('{') else {
                // A name alone takes whatever is newest.
                if dependency.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    found.push(Open::new(line, dependency, "any version"));
                }
                continue;
            };
            let parts = entries(tuple);
            let Some((name, rest)) = parts.split_first() else { continue };
            let Some(last) = rest.last() else { continue };
            if let Some(source) = last.strip_prefix('{') {
                let source = entries(source);
                if matches!(source.first(), Some(&"git" | &"git_subdir")) {
                    let reference = source.iter().find_map(|s| {
                        let parts = entries(s.strip_prefix('{')?);
                        Some((*parts.first()?, literal(parts.get(1)?)?))
                    });
                    match reference {
                        Some(("ref", commit)) if is_commit(commit) => {}
                        Some((kind, value)) => found.push(Open::new(line, *name, format!("git {kind} {value}"))),
                        None => found.push(Open::new(line, *name, "git default branch")),
                    }
                }
            } else if let Some(requirement) = literal(last)
                && !is_exact(requirement)
            {
                found.push(Open::new(line, *name, requirement));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> Vec<(usize, String, String)> {
        unpinned(path, text).into_iter().map(|o| (o.line, o.name, o.spec)).collect()
    }

    fn open(line: usize, name: &str, spec: &str) -> (usize, String, String) {
        (line, name.to_owned(), spec.to_owned())
    }

    #[test]
    fn reads_both_files() {
        let sha = "0123456789012345678901234567890123456789";
        let mix = format!(
            r#"defp deps do
  [
    {{:a, "~> 1.0"}},
    {{:b, "== 1.2.3"}},
    {{:c, "1.2.3"}},
    # {{:gone, ">= 0"}},
    {{:d, git: "https://example.org/d", branch: "main"}},
    {{:e, github: "o/e", ref: "{sha}"}},
    {{:f, path: "../f"}},
    {{:g, ">= 0.0.0", only: :dev}}
  ]
end
def x, do: {{:ok, "text"}}
"#
        );
        assert_eq!(found("mix.exs", &mix), [open(3, "a", "~> 1.0"), open(7, "d", "git branch main"), open(10, "g", ">= 0.0.0")]);
        let rebar = format!(
            "{{deps, [\n  {{a, \"2.0.0\"}},\n  {{b, \"~> 1\"}},\n  c,\n  {{d, {{git, \"https://example.org/d\", {{tag, \"v1\"}}}}}},\n  {{e, {{git, \"https://example.org/e\", {{ref, \"{sha}\"}}}}}}\n]}}.\n"
        );
        assert_eq!(found("rebar.config", &rebar), [open(3, "b", "~> 1"), open(4, "c", "any version"), open(5, "d", "git tag v1")]);
    }
}

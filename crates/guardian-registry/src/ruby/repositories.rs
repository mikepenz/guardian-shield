//! The gem servers that a Gemfile, a lockfile and the settings of Bundler and RubyGems name.

use crate::{Address, addresses};
use guardian_format::{unquote, yaml_tree};

/// Settings of Bundler in a project.
pub(super) const PROJECT: &[&str] = &[".bundle/config"];

/// RubyGems reads the second only without the first.
pub(super) const HOME: &[&str] = &[".gemrc", ".config/gem/gemrc", ".bundle/config"];

pub(super) fn is_settings(file: &str) -> bool {
    matches!(file, "Gemfile" | "gems.rb") || file.ends_with(".gemfile")
}

pub(super) fn repositories(file: &str, body: &[u8]) -> Vec<Address> {
    let text = std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    match file {
        "Gemfile.lock" | "gems.locked" => addresses(lockfile(text)),
        ".gemrc" | "gemrc" => addresses(gemrc(text)),
        "config" => addresses(mirrors(text)),
        _ if is_settings(file) => addresses(sources(text)),
        _ => Vec::new(),
    }
}

/// The remotes of the `GEM` sections. Those of Git and folders are no gem servers.
fn lockfile(text: &str) -> impl Iterator<Item = &str> {
    let mut gems = false;
    text.lines().filter_map(move |line| {
        if !line.is_empty() && !line.starts_with(' ') {
            gems = line.trim_end() == "GEM";
        }
        line.strip_prefix("  remote: ").filter(|_| gems)
    })
}

/// A line of Ruby without its comment.
fn code(line: &str) -> &str {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return &line[..i],
            _ => {}
        }
    }
    line
}

/// Without a login that is put together when the file runs, as in `https://#{ENV["KEY"]}@host`.
fn without_login(url: &str) -> String {
    match url.split_once("://").and_then(|(scheme, rest)| Some((scheme, rest.rsplit_once('@')?))) {
        Some((scheme, (login, server))) if login.contains("#{") => format!("{scheme}://{server}"),
        _ => url.into(),
    }
}

/// `source "…"`, `source: "…"` and `:source => "…"` of a Gemfile.
fn sources(text: &str) -> impl Iterator<Item = String> {
    text.lines().flat_map(|line| {
        let line = code(line);
        line.match_indices("source").filter_map(|(i, word)| {
            // Not the end of another word, such as `git_source`.
            if line[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            let rest = &line[i + word.len()..];
            let rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
            let rest = rest.strip_prefix("=>").or_else(|| rest.strip_prefix('(')).unwrap_or(rest).trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            // A quote inside `#{…}` does not end the text.
            let (mut open, rest) = (0, &rest[1..]);
            let end = rest.char_indices().find(|(i, c)| {
                open += usize::from(rest[*i..].starts_with("#{"));
                open -= usize::from(*c == '}' && open > 0);
                *c == quote && open == 0
            })?;
            Some(without_login(&rest[..end.0]))
        })
    })
}

/// The `:sources:` of a gemrc, and the servers in the options it adds to commands.
fn gemrc(text: &str) -> Vec<&str> {
    let (mut found, mut listed) = (Vec::new(), false);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(item) = line.strip_prefix("- ").filter(|_| listed) {
            found.push(unquote(item.split(" #").next().unwrap_or(item)));
            continue;
        }
        let (name, value) = line.split_once(": ").unwrap_or((line.strip_suffix(':').unwrap_or(line), ""));
        let sources = matches!(name, ":sources" | "sources");
        listed = sources && value.trim().is_empty();
        if sources {
            found.extend(value.trim().trim_start_matches('[').trim_end_matches(']').split(',').map(unquote));
        }
        let mut words = value.split([' ', '\t', '"', '\'']).filter(|w| !w.is_empty());
        while let Some(word) = words.next() {
            match word {
                "-s" | "--source" => found.extend(words.next()),
                w => found.extend(w.strip_prefix("--source=")),
            }
        }
    }
    found
}

/// Where Bundler is told to go instead of a server, such as `BUNDLE_MIRROR__HTTPS://RUBYGEMS__ORG/`.
fn mirrors(text: &str) -> impl Iterator<Item = &str> {
    yaml_tree(text).into_iter().filter_map(|(name, value)| {
        let [name] = name[..] else { return None };
        let name = name.to_ascii_uppercase();
        (name.starts_with("BUNDLE_MIRROR__") && !name.contains("FALLBACK_TIMEOUT")).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        repositories(file, body.as_bytes()).iter().map(Address::to_string).collect()
    }

    #[test]
    fn settings_and_lockfiles() {
        for (file, body, expected) in [
            (
                "Gemfile",
                "source \"https://rubygems.org\"\nsource 'https://a.test/gems' do\n  gem \"x\"\nend\ngem \"y\", source: \"https://b.test\"\ngem \"z\", :source => 'https://c.test'\nsource(\"https://d.test\")\nsource \"https://#{ENV[\"USER\"]}:#{ENV['KEY']}@e.test/\"\nsource \"https://me:pw@f.test\" # source \"https://no.test\"\n# source \"https://no.test\"\ngit_source(:x) { |r| \"https://no.test/#{r}\" }\ngit_source \"https://no.test\"\ngem \"g\", git: \"https://no.test/g.git\"\nsource ENV[\"MIRROR\"]\nsources \"https://no.test\"\n",
                &[
                    "https://a.test/gems/",
                    "https://b.test/",
                    "https://c.test/",
                    "https://d.test/",
                    "https://e.test/",
                    "https://f.test/",
                    "https://rubygems.org/",
                ][..],
            ),
            (
                "Gemfile.lock",
                "GIT\n  remote: https://no.test/x.git\n\nGEM\n  remote: https://a.test/\n  specs:\n    x (1.0)\n\nPATH\n  remote: https://no.test\n",
                &["https://a.test/"],
            ),
            (
                ".gemrc",
                "---\n:backtrace: true\n:sources:\n- https://a.test\n  - \"http://b.test:9292\" # old\n:update_sources: true\ninstall: --no-document --source https://c.test\ngem: \"-s https://d.test --source=https://e.test\"\n:other:\n- https://no.test\n",
                &["http://b.test:9292/", "https://a.test/", "https://c.test/", "https://d.test/", "https://e.test/"],
            ),
            ("gemrc", "sources: [https://a.test, 'https://b.test']\n", &["https://a.test/", "https://b.test/"]),
            (
                "config",
                "---\nBUNDLE_MIRROR__HTTPS://RUBYGEMS__ORG/: \"https://a.test/gems\"\nBUNDLE_MIRROR__ALL: 'https://b.test'\nBUNDLE_MIRROR__ALL__FALLBACK_TIMEOUT/: \"true\"\nBUNDLE_HTTPS://NO__TEST/: \"user:token\"\nBUNDLE_PATH: \"vendor/bundle\"\n",
                &["https://a.test/gems/", "https://b.test/"],
            ),
        ] {
            assert_eq!(found(file, body), expected, "{file} {body}");
        }
    }

    #[test]
    fn names_of_settings_files() {
        for name in ["Gemfile", "gems.rb", "rails_7.gemfile"] {
            assert!(is_settings(name), "{name}");
        }
        for name in ["Gemfile.lock", "a.gemspec", "Rakefile", "config"] {
            assert!(!is_settings(name), "{name}");
        }
    }
}

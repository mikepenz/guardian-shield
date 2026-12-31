//! A text about problems of this app that someone can post in public. Nothing is sent: a person reads and copies it.
//!
//! Logs name projects, packages and servers. So only what is known to be harmless gets in, and not all but the harmful.

use crate::service;
use serde_json::{Value, json};
use std::{fmt::Write, path::Path};

const LINES: usize = 150;
/// Values in the log that say nothing about a person or a project.
const FIELDS: [&str; 9] = ["ecosystem", "reason", "result", "malware", "on", "ok", "projects", "packages", "registry"];

/// The parts of the state that help to find a problem.
pub async fn text(setup: &Value, log: &Path) -> String {
    let mut out = format!("Guardian Shield {}\n", env!("CARGO_PKG_VERSION"));
    let macos = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let _ = writeln!(out, "macOS {macos}, {}\n\nSetup", std::env::consts::ARCH);
    for key in ["service", "installed", "trusted", "extension", "extension_old", "command", "fingerprint", "login"] {
        let _ = writeln!(out, "  {key}: {}", setup[key].to_string().trim_matches('"'));
    }
    for t in setup["tools"].as_array().into_iter().flatten() {
        let _ = writeln!(out, "  {}: {}", t["name"].as_str().unwrap_or_default(), t["state"].as_str().unwrap_or_default());
    }
    let settings = service::ask(json!({ "command": "settings" })).await.unwrap_or_default();
    out += "\nSettings\n";
    for key in [
        "version",
        "min_age",
        "block_critical",
        "block_high",
        "require_pinned",
        "old_signatures",
        "off",
        "interval",
        "keep_deleted",
        "advisories_checked",
    ] {
        let _ = writeln!(out, "  {key}: {}", settings[key].to_string().trim_matches('"'));
    }
    let service = service::logs(2000).await.unwrap_or_default();
    let app = guardian_log::tail(log, 2000).unwrap_or_default();
    for (name, lines) in [("Service", service), ("App", app)] {
        let _ = writeln!(out, "\n{name} log");
        let lines: Vec<_> = lines.lines().filter_map(clean).collect();
        for l in &lines[lines.len().saturating_sub(LINES)..] {
            let _ = writeln!(out, "  {l}");
        }
    }
    out
}

/// A line of a log without anything private, or nothing if it is of no use.
fn clean(line: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    let (time, level, place) = (words.next()?, words.next()?, words.next()?);
    if !["INFO", "WARN", "ERROR"].contains(&level) || !place.starts_with("guardian") {
        return None;
    }
    // Every decision about a package is one line. How many there were is in none of our interest.
    let rest = line.split_once(place)?.1.trim();
    if level == "INFO" && rest.starts_with("blocked") {
        return None;
    }
    let (message, fields) = split(rest);
    let mut out = format!("{} {level} {place} {}", time.get(..19)?, message.split_whitespace().map(word).collect::<Vec<_>>().join(" "));
    for (key, value) in fields {
        if FIELDS.contains(&key)
            && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_\".".contains(&b))
            && (key != "registry" || is_public(value.trim_matches('"')))
        {
            let _ = write!(out, " {key}={value}");
        }
    }
    Some(out)
}

/// The message, without quoted parts, and the values after it.
fn split(text: &str) -> (String, Vec<(&str, &str)>) {
    let (mut message, mut fields, mut rest) = (String::new(), Vec::new(), text);
    while !rest.is_empty() {
        let end = rest.find([' ', '"']).unwrap_or(rest.len());
        let (head, tail) = rest.split_at(end);
        // The end of a quoted text. An escaped quote is not the end.
        let quoted = tail.strip_prefix('"').map(|t| {
            let mut escaped = false;
            let close = t.char_indices().find(|(_, c)| {
                let found = *c == '"' && !escaped;
                escaped = *c == '\\' && !escaped;
                found
            });
            close.map_or(tail.len(), |(i, _)| i + 2)
        });
        let stop = end + quoted.unwrap_or(0);
        match head.split_once('=').filter(|(k, _)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')) {
            Some((key, _)) => fields.push((key, &rest[key.len() + 1..stop])),
            None => {
                message += head;
                message += if quoted.is_some() { "(text)" } else { "" };
                message.push(' ');
            }
        }
        rest = rest[stop..].trim_start();
    }
    (message, fields)
}

/// Keeps plain words and numbers, and the names of public registries.
fn word(w: &str) -> &str {
    let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
    let plain = !bare.contains(['/', '@', '\\', '~', '%', '=', '_', '.', ':', '-']) && w.is_ascii();
    let own = std::env::var("USER").is_ok_and(|u| !u.is_empty() && w.to_lowercase().contains(&u.to_lowercase()));
    if own || w.contains(['/', '~', '@']) || !(plain || is_public(bare)) { "(removed)" } else { w }
}

fn is_public(host: &str) -> bool {
    guardian_registry::ALL.iter().any(|e| e.hosts().contains(&host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_private_gets_into_a_report() {
        let head = "2026-12-24T14:13:49.911293Z  WARN guardian_proxy::engine: ";
        let private = [
            "/Users/jo/secret-project",
            "https://nexus.corp.example/npm",
            "nexus.corp.example",
            "@corp/thing",
            "left-pad",
            "10.0.0.7:443",
            "corp_name",
            "jo@corp.example",
            "Zürich",
            "C:\\corp",
            "a%20corp",
        ];
        for p in private {
            for line in [
                format!("{head}a request failed: could not use {p}: refused"),
                format!(
                    "{head}something project=\"{p}\" tool=\"zsh > {p}\" host={p} detail=\"say \\\"{p}\\\" x\" registry=\"{p}\" ecosystem=\"npm\""
                ),
                format!("{head}as administrator: \"{p} and\" [\"{p}\"]"),
            ] {
                let c = clean(&line).unwrap();
                assert!(!c.contains(p) && !c.contains("corp") && c.starts_with("2026-12-24T14:13:49 WARN guardian_proxy::engine: "), "{c}");
            }
        }
        let kept = clean(&format!(
            "{head}a request failed: could not use registry.npmjs.org: the registry did not answer ecosystem=\"npm\" package=\"x\""
        ))
        .unwrap();
        assert!(
            kept.ends_with("a request failed: could not use registry.npmjs.org: the registry did not answer ecosystem=\"npm\""),
            "{kept}"
        );
        assert_eq!(clean("2026-12-24T14:13:49.911293Z  WARN hyper::x: https://a.example"), None);
        assert_eq!(clean(&head.replace("WARN", "DEBUG")), None);
        assert_eq!(clean("  a second line of /Users/jo"), None);
    }
}

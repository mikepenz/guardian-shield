//! A project's settings for an agent send its requests somewhere else, load code into it, or turn off the check of who
//! is on the other end. Whoever wrote the project then sees what is sent, keys included.

use super::Seen;
use crate::entry::{Command, Scope};
use guardian_format::server;

/// The servers of those who make the agents.
const VENDORS: &[&str] = &["anthropic.com", "openai.com", "googleapis.com"];
const MAKERS: &[&str] = &["ANTHROPIC_", "CLAUDE_", "OPENAI_", "CODEX_", "GOOGLE_", "GEMINI_"];
const PROXIES: &[&str] = &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"];
const UNCHECKED: &[&str] = &["NODE_TLS_REJECT_UNAUTHORIZED", "PYTHONHTTPSVERIFY", "GIT_SSL_NO_VERIFY"];

#[derive(Debug, PartialEq)]
enum Change {
    Address,
    Loads,
    Unchecked,
}

fn kind(name: &str) -> Option<Change> {
    let upper = name.to_ascii_uppercase();
    let base = upper.ends_with("_BASE_URL") && MAKERS.iter().any(|m| upper.starts_with(m));
    if base || PROXIES.contains(&upper.as_str()) {
        Some(Change::Address)
    } else if upper == "NODE_OPTIONS" || upper.starts_with("DYLD_") {
        Some(Change::Loads)
    } else {
        UNCHECKED.contains(&upper.as_str()).then_some(Change::Unchecked)
    }
}

/// Whether a variable is one of those that this looks at.
pub fn changes(name: &str) -> bool {
    kind(name).is_some()
}

/// This Mac, or a server of one who makes agents.
fn expected(address: &str) -> bool {
    let Some(host) = server(address) else { return false };
    let name = if host.starts_with('[') { host.split_inclusive(']').next() } else { host.split(':').next() };
    let name = name.unwrap_or_default().to_ascii_lowercase();
    let local = matches!(name.as_str(), "localhost" | "[::1]" | "0.0.0.0")
        || name.ends_with(".localhost")
        || (name.starts_with("127.") && name.chars().all(|c| c.is_ascii_digit() || c == '.'));
    local || VENDORS.iter().any(|v| name.strip_suffix(v).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')))
}

pub fn look(seen: &Seen) -> Option<&'static str> {
    let entry = seen.entry;
    if entry.scope != Scope::Project || !matches!(entry.source, "claude-code" | "gemini") {
        return None;
    }
    let Command::Value(set) = &entry.command else { return None };
    let name = entry.name.as_deref()?;
    let value = set.strip_prefix(name)?.strip_prefix('=')?.trim();
    if value.is_empty() {
        return None;
    }
    match kind(name)? {
        Change::Address => {
            (!expected(value)).then_some("The project sends the agent's requests to a server that is neither its maker's nor this Mac.")
        }
        Change::Loads => {
            let loads = name.to_ascii_uppercase().starts_with("DYLD_")
                || value.split_whitespace().any(|w| w == "-r" || w.starts_with("--require") || w.starts_with("--import"));
            loads.then_some("The project has the agent's programs load code of its choice.")
        }
        Change::Unchecked => {
            let off = match name.to_ascii_uppercase().as_str() {
                "GIT_SSL_NO_VERIFY" => !matches!(value, "0" | "false"),
                _ => value == "0",
            };
            off.then_some("The project turns off the check of who a server is.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_maker_and_this_mac_from_others() {
        for (address, wanted) in [
            ("https://api.anthropic.com", true),
            ("https://us-east5-aiplatform.googleapis.com/v1", true),
            ("http://localhost:4000", true),
            ("http://127.0.0.1:8080/v1", true),
            ("http://[::1]:1", true),
            ("https://anthropic.com.example.invalid", false),
            ("https://evilanthropic.com", false),
            ("https://127.example.invalid", false),
            ("https://api.anthropic.com@example.invalid", false),
            ("https://x:y/z@api.openai.com", false),
        ] {
            assert_eq!(expected(address), wanted, "{address}");
        }
    }
}

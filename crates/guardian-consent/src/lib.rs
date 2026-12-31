//! Which commands loosen protection, so that a person has to agree. The app asks the person, and the service checks for
//! itself that nobody left the question out.

use serde_json::Value;

/// The command that tells how things are now, for [`reason`]. Nothing if that makes no difference.
pub fn compared_with(command: &Value) -> Option<&'static str> {
    match command["command"].as_str() {
        Some("set") => Some("settings"),
        Some("cover-repositories") => Some("repositories"),
        _ => None,
    }
}

/// Whether a setting only gets stricter than it is now, or has nothing to do with protection.
fn stricter(c: &Value, now: &Value) -> bool {
    let key = c["key"].as_str().unwrap_or_default();
    let Some(new) = c["value"].as_i64() else { return false };
    match key {
        // Malware found later is noticed however long deleted projects are kept. A download that waits for an answer
        // still needs one that is confirmed.
        "detailed_log" | "keep_deleted" | "hold_minutes" => true,
        // Public news and what to be told of it. Nothing that may be downloaded changes.
        "alert_list" | "alert_rest" => true,
        key if key.starts_with("feed:") => true,
        // Looking at more. The model is another matter: it sends something away.
        "watch" => new != 0,
        // The service tells the wait in days, and takes it in seconds.
        "min_age" => now["min_age"].as_i64().is_some_and(|days| new >= days * 86_400),
        "block_critical" | "block_high" | "require_https" | "require_pinned" | "signed" => new != 0,
        "old_signatures" => new == 0,
        key if key.starts_with("direct:") => new == 0,
        key if key.starts_with("signed:") || key.starts_with("wait:") => new != 0,
        "advisory_interval" => now["interval"].as_i64().is_some_and(|i| new <= i),
        _ => false,
    }
}

/// Whether every repository that is checked now stays checked. `now` is the list of them.
fn covers_more(c: &Value, now: &Value) -> bool {
    let (Some(ids), Some(all)) = (c["ids"].as_array(), now.as_array()) else { return false };
    all.iter().filter(|r| r["status"] == "checked").all(|r| ids.contains(&r["id"]))
}

/// What macOS shows after "Guardian Shield is trying to", or nothing if the command loosens nothing.
/// `now` is how the settings are at the moment.
pub fn reason(c: &Value, now: &Value) -> Option<String> {
    let text = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
    match c["command"].as_str().unwrap_or_default() {
        "watch" | "overview" | "notices" | "packages" | "projects" | "statistics" | "live" | "settings" | "history" | "details"
        | "advisories" | "feed" | "alerts" | "mirrors" | "posture" | "repositories" | "commits" => None,
        // Names and lists allow nothing.
        "alert-words" | "name-project" | "archive-project" | "import" | "imported" | "found-repositories" | "downloads" => None,
        // Stops more commits, or takes something off a list of the person.
        "disallow-secret" | "dismiss-stopped" => None,
        "commit-check" if c["on"] == true => None,
        // It only warns, but it is one more thing that is then looked for.
        "commit-check" if c["named"] == true => Some("stop warning about passwords by name".into()),
        "commit-check" if c["skipped"] == true => Some("let commits that skip hooks through unchecked".into()),
        "commit-check" => Some("stop checking commits".into()),
        "allow-secret" if c["everywhere"] == true => Some("let what stopped a commit, such as a secret, through in every commit".into()),
        "allow-secret" => Some("let a file be committed with what stopped it, such as a secret".into()),
        // Only makes a certificate that nobody trusts yet.
        "prepare-repositories" => None,
        "cover-repositories" if covers_more(c, now) => None,
        "cover-repositories" => Some("stop checking a repository, so its packages download unchecked".into()),
        "allow-repository" if c["on"] == false => None,
        "allow-repository" => Some("use a repository without encryption, where anyone on the way can change packages".into()),
        "repository-waits" if c["on"] == true => None,
        "repository-waits" => Some("let new versions from a repository through without waiting".into()),
        // Hides a report in the lists. What may be downloaded stays the same, and malware cannot be hidden.
        "not-relevant" => None,
        // The same for a warning about a moved version: nothing is let through that was held back.
        "stamps" | "moved-fine" => None,
        "keep-waiting" | "clear-waiting" | "forget-failed" | "resume" | "revoke" | "untrust" => None,
        // The app says whether it can show a notification, which decides whether a refusal waits for an answer.
        "can-tell" => None,
        "protection" if c["on"] == true => None,
        "protection" => Some("turn off all protection, so packages download unchecked".into()),
        "allow" if c["once"] == true => Some(format!("allow one download of {} {}", text("package"), text("version"))),
        "allow" => Some(format!("allow {} {}", text("package"), text("version"))),
        "allow-all" => Some(format!("allow new versions without waiting for {} minutes", c["minutes"])),
        "rule" if (c["kind"] == "deny" && c["on"] == true) || (c["kind"] == "unsigned" && c["on"] == false) => None,
        "rule" if c["kind"] == "deny" => Some(format!("allow {} again, which you blocked", text("pattern"))),
        "rule" => Some(format!("use packages from {} without a signature", text("pattern"))),
        "trust" => Some(format!("always trust new versions of {}", text("pattern"))),
        // Decides where packages come from, and going back can bring in a stranger's package with the name of a private one.
        "set-mirror" => Some(match c["url"].as_str() {
            Some(url) => format!("fetch packages from {url} instead of {}", text("registry")),
            None => format!("fetch packages from {} again, without the mirror", text("registry")),
        }),
        // Reading what was seen, and emptying that list, change nothing about what is allowed.
        "watch-list" | "watch-clear" | "watch-forget" => None,
        "watch-accept" => Some(format!("stop telling you when {} opens {}", text("program"), text("file"))),
        "watch-approve" => Some(format!("stop telling you about any file with secrets that {} opens or changes", text("program"))),
        "watch-key" if c["key"].is_string() => Some("save the key that unusual file reads are sent with".into()),
        "watch-key" => Some("remove the key, so unusual file reads get no second opinion".into()),
        "set" if stricter(c, now) => None,
        "set" if text("key") == "require_pinned" => Some("let commits add versions that are not pinned".into()),
        "set" if c["key"] == "watch" => Some("stop watching which programs read your secret files".into()),
        "set" if c["key"] == "watch_model" && c["value"] != 0 => Some("send program names of unusual file reads to OpenRouter".into()),
        "set" if c["key"] == "watch_model" => Some("stop asking a model about unusual file reads".into()),
        "set" if text("key").starts_with("direct:") => {
            Some(format!("let tools for {} download straight from the registry, unchecked", &text("key")["direct:".len()..]))
        }
        // Anything new asks, until someone decides that it need not.
        _ => Some("change how packages are checked".into()),
    }
}

/// The one question for several versions that a person decides about together. `Err` if the set holds anything else than
/// allowing versions and leaving them to wait: one agreement never covers another kind of change.
pub fn reason_for_all(commands: &[Value]) -> Result<Option<String>, &'static str> {
    if commands.iter().any(|c| !matches!(c["command"].as_str(), Some("allow" | "keep-waiting"))) {
        return Err("only versions can be decided together");
    }
    // Every one is named, so nobody agrees to what they were not told.
    let mut all: Vec<String> = commands.iter().filter_map(|c| reason(c, &Value::Null)).collect();
    let Some(last) = all.pop() else { return Ok(None) };
    if all.is_empty() {
        return Ok(Some(last));
    }
    let first = all.remove(0);
    let more = all.iter().chain([&last]).map(|r| r.strip_prefix("allow ").unwrap_or(r));
    let mut text = first;
    for (i, next) in more.enumerate() {
        text += if i == all.len() { " and " } else { ", " };
        text += next;
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_question_names_every_version_of_a_set() {
        let allow = |p: &str, once: bool| json!({ "command": "allow", "package": p, "version": "1", "once": once });
        let wait = json!({ "command": "keep-waiting", "package": "w", "version": "1" });
        let ask = |all: &[Value]| reason_for_all(all).unwrap();
        assert_eq!(ask(&[allow("a", false), wait.clone()]).unwrap(), "allow a 1");
        assert_eq!(ask(&[allow("a", false), allow("b", false)]).unwrap(), "allow a 1 and b 1");
        assert_eq!(
            ask(&[allow("a", false), wait.clone(), allow("b", false), allow("c", true)]).unwrap(),
            "allow a 1, b 1 and one download of c 1"
        );
        assert_eq!(ask(&[wait.clone(), wait.clone()]), None, "waiting loosens nothing");
        assert_eq!(ask(&[]), None);
        for other in ["protection", "trust", "allow-all", "set", "rule", "something-new"] {
            assert!(reason_for_all(&[allow("a", false), json!({ "command": other })]).is_err(), "{other}");
        }
    }

    #[test]
    fn everything_that_loosens_protection_needs_a_person() {
        let now = json!({ "min_age": 7, "block_critical": true, "interval": 3600 });
        for c in [
            json!({ "command": "allow", "package": "a", "version": "1" }),
            json!({ "command": "allow", "package": "a", "version": "1", "once": true }),
            json!({ "command": "set", "key": "watch", "value": 0 }),
            json!({ "command": "set", "key": "watch_model", "value": 1 }),
            json!({ "command": "set", "key": "watch_model", "value": 0 }),
            json!({ "command": "watch-key", "key": "sk" }),
            json!({ "command": "watch-key", "key": null }),
            json!({ "command": "watch-accept", "id": "a", "program": "/x/tool", "file": "~/.netrc" }),
            json!({ "command": "watch-approve", "id": "a", "program": "/x/tool" }),
            json!({ "command": "allow-all", "minutes": 15 }),
            json!({ "command": "trust", "pattern": "@a/*" }),
            json!({ "command": "rule", "kind": "deny", "pattern": "a", "on": false }),
            json!({ "command": "rule", "kind": "unsigned", "pattern": "a", "on": true }),
            json!({ "command": "protection", "on": false }),
            json!({ "command": "protection" }),
            json!({ "command": "set", "key": "min_age", "value": 6 * 86400 }),
            json!({ "command": "set", "key": "min_age", "value": 0 }),
            json!({ "command": "set", "key": "block_critical", "value": 0 }),
            json!({ "command": "set", "key": "block_high", "value": 0 }),
            json!({ "command": "set", "key": "require_https", "value": 0 }),
            json!({ "command": "set", "key": "require_pinned", "value": 0 }),
            json!({ "command": "set", "key": "old_signatures", "value": 1 }),
            json!({ "command": "set", "key": "signed:npm", "value": 0 }),
            json!({ "command": "set", "key": "signed", "value": 0 }),
            json!({ "command": "set", "key": "direct:npm", "value": 1 }),
            json!({ "command": "set", "key": "wait:homebrew", "value": 0 }),
            json!({ "command": "set", "key": "advisory_interval", "value": 86400 }),
            json!({ "command": "set", "key": "something-new", "value": 1 }),
            json!({ "command": "confirm-with" }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": "https://nexus.example.com/npm", "login": { "kind": "keep" } }),
            json!({ "command": "set-mirror", "registry": "registry.npmjs.org", "url": null, "login": { "kind": "none" } }),
            json!({ "command": "allow-repository", "id": 1, "on": true }),
            json!({ "command": "allow-repository", "id": 1 }),
            json!({ "command": "repository-waits", "id": 1, "on": false }),
            json!({ "command": "cover-repositories", "ids": [1] }),
            json!({ "command": "commit-check", "skipped": false, "on": false }),
            json!({ "command": "commit-check", "skipped": true, "on": false }),
            json!({ "command": "commit-check", "named": true, "on": false }),
            json!({ "command": "allow-secret", "id": "a", "everywhere": false }),
            json!({ "command": "allow-secret", "id": "a", "everywhere": true }),
            json!({ "command": "something-new" }),
            json!({}),
        ] {
            assert!(reason(&c, &now).is_some() && reason(&c, &Value::Null).is_some(), "{c}");
        }
        for c in [
            json!({ "command": "overview" }),
            // The Statistics screen asks this every second.
            json!({ "command": "live" }),
            json!({ "command": "feed", "all": true }),
            json!({ "command": "alerts" }),
            json!({ "command": "alert-words", "words": ["Apache"] }),
            json!({ "command": "set", "key": "feed:pwnwatch", "value": 1 }),
            json!({ "command": "set", "key": "alert_rest", "value": 0 }),
            json!({ "command": "mirrors" }),
            json!({ "command": "revoke", "id": 1 }),
            json!({ "command": "protection", "on": true }),
            json!({ "command": "name-project", "path": "/p", "name": "x" }),
            json!({ "command": "archive-project", "path": "/p", "on": true }),
            json!({ "command": "set", "key": "min_age", "value": 14 * 86400 }),
            json!({ "command": "set", "key": "block_critical", "value": 1 }),
            json!({ "command": "set", "key": "block_high", "value": 1 }),
            json!({ "command": "set", "key": "require_pinned", "value": 1 }),
            json!({ "command": "set", "key": "watch", "value": 1 }),
            json!({ "command": "watch-list" }),
            json!({ "command": "watch-clear" }),
            json!({ "command": "watch-forget", "who": "file:a", "file": "~/.netrc", "wrote": false }),
            json!({ "command": "set", "key": "old_signatures", "value": 0 }),
            json!({ "command": "set", "key": "advisory_interval", "value": 3600 }),
            json!({ "command": "set", "key": "detailed_log", "value": 0 }),
            json!({ "command": "set", "key": "hold_minutes", "value": 15 }),
            json!({ "command": "can-tell", "on": true }),
            json!({ "command": "set", "key": "signed:npm", "value": 1 }),
            json!({ "command": "allow-repository", "id": 1, "on": false }),
            json!({ "command": "repository-waits", "id": 1, "on": true }),
            json!({ "command": "commits" }),
            json!({ "command": "commit-check", "skipped": true, "on": true }),
            json!({ "command": "commit-check", "named": true, "on": true }),
            json!({ "command": "disallow-secret", "id": "a" }),
            json!({ "command": "dismiss-stopped", "id": "a" }),
            json!({ "command": "downloads", "ecosystem": "homebrew", "files": [] }),
            json!({ "command": "stamps", "ecosystem": "swift", "found": [] }),
            json!({ "command": "moved-fine", "ecosystem": "swift", "package": "a", "version": "1.0.0", "stands_for": ["b"], "reason": "c" }),
        ] {
            assert!(reason(&c, &now).is_none(), "{c}");
        }
        let now = json!([{ "id": 1, "status": "checked" }, { "id": 2, "status": "open" }]);
        for (ids, asks) in [(json!([1, 2]), false), (json!([1]), false), (json!([2]), true), (json!([]), true), (Value::Null, true)] {
            assert_eq!(reason(&json!({ "command": "cover-repositories", "ids": ids }), &now).is_some(), asks, "{ids}");
        }
    }
}

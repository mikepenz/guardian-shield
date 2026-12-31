//! Home folders made of conversations. Every secret here is invented.

use super::*;
use serde_json::json;
use std::os::unix::fs::{PermissionsExt as _, symlink};

fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// Built from parts, so that this file holds no token.
fn token() -> String {
    format!("{}{}", concat!("gh", "p_"), "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0Tex7Q")
}
/// A password of no known form.
const PASSWORD: &str = "kV8#mQ2\"pL9xTz4";

fn record(day: &str, said: &str) -> String {
    json!({ "cwd": "/work/harbor", "timestamp": format!("{day}T10:00:00Z"), "message": { "content": said } }).to_string() + "\n"
}

fn look(home: &Path, cache: &mut Cache) -> Conversations {
    let out = conversations(home, &[home.join("work")], cache);
    assert!(out.unread.is_empty(), "{:?}", out.unread);
    out
}

const ONE: &str = ".claude/projects/-work-harbor/aaaa.jsonl";
const UNDER: &str = ".claude/projects/-work-harbor/aaaa/subagents/agent-1.jsonl";
const TWO: &str = ".claude/projects/-work-harbor/bbbb.jsonl";

#[test]
fn a_secret_is_told_once_with_every_conversation_it_is_in() {
    let home = tempfile::tempdir().unwrap();
    let token = token();
    write(home.path(), ONE, &(record("2026-03-01", "hello") + &record("2026-03-02", &format!("{token} and {token}"))));
    write(home.path(), UNDER, &record("2026-03-02", &token));
    write(home.path(), TWO, &record("2026-03-05", &format!("export T={token}")));
    let out = look(home.path(), &mut Cache::default());
    let [leak] = out.leaks.as_slice() else { panic!("{:?}", out.leaks) };
    assert_eq!((leak.conversations, leak.times, leak.kind), (2, 4, Kind::Token));
    assert!(leak.hint.ends_with("ex7Q"), "{}", leak.hint);
    let newest = &leak.spots[0];
    assert_eq!((newest.line, newest.day.as_deref(), newest.folder.as_deref()), (1, Some("2026-03-05"), Some("/work/harbor")));
    assert_eq!(leak.spots.last().unwrap().line, 2);
    assert!(leak.still_in.is_none());
    assert!(!serde_json::to_string(&out).unwrap().contains(&token));
}

#[test]
fn a_password_of_a_file_is_found_by_its_value() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "work/harbor/.env", &format!("DB_PASSWORD='{PASSWORD}'\n"));
    write(home.path(), ONE, &record("2026-03-01", &format!("the file says DB_PASSWORD={PASSWORD}")));
    write(home.path(), ".claude/paste-cache/1.txt", &format!("psql says {PASSWORD}\n"));
    let out = look(home.path(), &mut Cache::default());
    let [leak] = out.leaks.as_slice() else { panic!("{:?}", out.leaks) };
    assert_eq!((leak.conversations, leak.times, leak.kind), (2, 2, Kind::Password));
    let still = leak.still_in.as_ref().unwrap();
    assert_eq!((still.key.as_str(), still.line), ("DB_PASSWORD", 1));
    assert!(!serde_json::to_string(&out).unwrap().contains("mQ2"));
}

#[test]
fn a_token_that_still_lies_in_a_file_says_where() {
    let home = tempfile::tempdir().unwrap();
    let token = token();
    write(home.path(), ".zshrc", &format!("export GITHUB_TOKEN={token}\n"));
    write(home.path(), ONE, &record("2026-03-01", &token));
    let out = look(home.path(), &mut Cache::default());
    assert_eq!(out.leaks.len(), 1);
    assert_eq!(out.leaks[0].title, "GitHub token");
    assert_eq!(out.leaks[0].still_in.as_ref().unwrap().key, "GITHUB_TOKEN");
}

#[test]
fn only_changed_files_are_read_again() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ONE, &record("2026-03-01", &token()));
    write(home.path(), TWO, &record("2026-03-01", "nothing"));
    let mut cache = Cache::default();
    let first = look(home.path(), &mut cache);
    assert_eq!((first.files, first.read), (2, 2));
    let again = look(home.path(), &mut cache);
    assert_eq!((again.read, again.leaks.len()), (0, 1));
    assert_eq!(again.leaks[0].id, first.leaks[0].id);
    write(home.path(), TWO, &record("2026-03-02", &token()));
    let grown = look(home.path(), &mut cache);
    assert_eq!((grown.read, grown.leaks[0].conversations), (1, 2));
    fs::remove_file(home.path().join(ONE)).unwrap();
    let less = look(home.path(), &mut cache);
    assert_eq!((less.read, less.leaks[0].conversations), (0, 1));
    // A new value to look for makes every file unread.
    write(home.path(), "work/harbor/.env", &format!("DB_PASSWORD='{PASSWORD}'\n"));
    assert_eq!(look(home.path(), &mut cache).read, 1);
}

#[test]
fn lines_are_counted_across_blocks_and_very_long_lines_are_read() {
    let home = tempfile::tempdir().unwrap();
    // Three blocks of short lines, then one line that is longer than a block.
    let short = "x".repeat(99) + "\n";
    let text = short.repeat(130_000) + &"y ".repeat(3 << 20) + &token() + "\n";
    write(home.path(), ONE, &text);
    let out = look(home.path(), &mut Cache::default());
    assert_eq!(out.leaks[0].spots[0].line, 130_001);
}

#[test]
fn links_and_pictures_are_left_alone() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "elsewhere/notes.txt", &token());
    write(home.path(), ".claude/projects/-w/aaaa/tool-results/shot.png", &token());
    symlink(home.path().join("elsewhere"), home.path().join(".claude/projects/-w/linked")).unwrap();
    assert!(look(home.path(), &mut Cache::default()).leaks.is_empty());
}

#[test]
fn every_agent_says_where_a_secret_is_from() {
    let home = tempfile::tempdir().unwrap();
    let token = token();
    let said = |record: serde_json::Value| record.to_string() + "\n";
    // Codex and Copilot say the folder in the first line only.
    write(
        home.path(),
        ".codex/sessions/2026/03/01/rollout-1.jsonl",
        &(said(json!({ "timestamp": "2026-03-01T10:00:00Z", "type": "session_meta", "payload": { "cwd": "/work/codex" } }))
            + &said(json!({ "timestamp": "2026-03-01T10:01:00Z", "type": "response_item", "payload": { "id": "item", "text": token } }))),
    );
    write(
        home.path(),
        ".copilot/session-state/one/events.jsonl",
        &(said(json!({ "timestamp": "2026-03-02T10:00:00Z", "data": { "context": { "cwd": "/work/copilot" } } }))
            + &said(json!({ "timestamp": "2026-03-02T10:01:00Z", "data": { "content": token } }))),
    );
    write(home.path(), ".gemini/tmp/harbor/chats/session-2.jsonl", &said(json!({ "timestamp": "2026-03-03T10:00:00Z", "content": token })));
    write(home.path(), ".gemini/tmp/harbor/tool-outputs/session-2/out.txt", &token);
    let out = look(home.path(), &mut Cache::default());
    let spots: Vec<_> = out.leaks[0].spots.iter().map(|s| (s.agent, s.folder.as_deref())).collect();
    assert_eq!(spots, [("Gemini CLI", None), ("Copilot CLI", Some("/work/copilot")), ("Codex", Some("/work/codex")), ("Gemini CLI", None)]);
    assert_eq!(out.leaks[0].conversations, 3);
}

#[test]
fn a_compressed_conversation_is_told_as_unread() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".codex/sessions/2026/03/01/rollout-1.jsonl.zst", "(compressed)");
    let out = conversations(home.path(), &[], &mut Cache::default());
    assert_eq!(out.unread.len(), 1);
}

#[test]
fn two_passwords_on_one_line_have_ids_of_their_own() {
    let home = tempfile::tempdir().unwrap();
    let said = format!("postgres://me:{}@db.internal.io/x and postgres://me:{}@db.internal.io/y", "Kq7vR2mXp9", "Zt4nW8cLb3");
    write(home.path(), ONE, &record("2026-03-01", &said));
    let out = look(home.path(), &mut Cache::default());
    let [a, b] = out.leaks.as_slice() else { panic!("{:?}", out.leaks) };
    assert_ne!(a.id, b.id);
}

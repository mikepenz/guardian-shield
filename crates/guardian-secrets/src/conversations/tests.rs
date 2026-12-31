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
fn two_passwords_on_one_line_have_ids_of_their_own() {
    let home = tempfile::tempdir().unwrap();
    let said = format!("postgres://me:{}@db.internal.io/x and postgres://me:{}@db.internal.io/y", "Kq7vR2mXp9", "Zt4nW8cLb3");
    write(home.path(), ONE, &record("2026-03-01", &said));
    let out = look(home.path(), &mut Cache::default());
    let [a, b] = out.leaks.as_slice() else { panic!("{:?}", out.leaks) };
    assert_ne!(a.id, b.id);
}

/// Removes the only secret there is, and gives back what was done.
fn remove_it(home: &Path, cache: &mut Cache) -> Removed {
    let found = look(home, cache);
    let [leak] = found.leaks.as_slice() else { panic!("{:?}", found.leaks) };
    remove(home, &[home.join("work")], cache, &leak.id).unwrap()
}

fn text(home: &Path, file: &str) -> String {
    fs::read_to_string(home.join(file)).unwrap()
}

#[test]
fn a_secret_is_overwritten_everywhere_and_nothing_else_moves() {
    let home = tempfile::tempdir().unwrap();
    let token = token();
    let zshrc = format!("export GITHUB_TOKEN={token}\n");
    write(home.path(), ".zshrc", &zshrc);
    let files = [
        (ONE, record("2026-03-01", "before") + &record("2026-03-02", &format!("t={token} twice {token}"))),
        (".claude/file-history/aaaa/1@v1", format!("{token}\n")),
        // Where it is joined to a word the look does not tell it, but it is the same secret.
        (".claude/paste-cache/1.txt", format!("x{token} end\n")),
    ];
    for (file, content) in &files {
        write(home.path(), file, content);
    }
    let mut cache = Cache::default();
    let done = remove_it(home.path(), &mut cache);
    assert_eq!((done.places, done.files, done.left), (4, 3, false));
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    for (file, content) in &files {
        assert_eq!(text(home.path(), file), content.replace(&token, &"*".repeat(token.len())), "{file}");
    }
    assert!(text(home.path(), ONE).lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()));
    // Files that are not conversations are left alone.
    assert_eq!(text(home.path(), ".zshrc"), zshrc);
    assert!(look(home.path(), &mut cache).leaks.is_empty());
}

#[test]
fn a_password_with_quotes_leaves_the_lines_readable() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "work/harbor/.env", &format!("DB_PASSWORD='{PASSWORD}'\n"));
    write(home.path(), ONE, &record("2026-03-01", &format!("it is {PASSWORD} here")));
    write(home.path(), ".claude/paste-cache/1.txt", PASSWORD);
    let done = remove_it(home.path(), &mut Cache::default());
    assert_eq!((done.places, done.left), (2, false));
    let line = text(home.path(), ONE);
    let said: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
    assert!(!line.contains("mQ2") && said["message"]["content"].as_str().unwrap().starts_with("it is **"));
    assert_eq!(text(home.path(), ".claude/paste-cache/1.txt"), "*".repeat(PASSWORD.len()));
}

#[test]
fn every_line_of_a_key_goes_however_it_is_written() {
    let home = tempfile::tempdir().unwrap();
    let lines = [
        "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeQz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg",
        "Vw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5UaVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5",
        "n8Kd2+Lp5/Qs9Wx==",
    ];
    let (begin, end) = (format!("-----BEGIN {}KEY-----", "PRIVATE "), format!("-----END {}KEY-----", "PRIVATE "));
    let key = format!("{begin}\n{}\n{end}\n", lines.join("\n"));
    let numbered: String = key.lines().enumerate().map(|(n, l)| format!("{}\t{l}\n", n + 1)).collect();
    write(home.path(), ONE, &(record("2026-03-01", &key) + &record("2026-03-01", &numbered)));
    write(home.path(), ".claude/file-history/aaaa/1@v1", &key);
    let done = remove_it(home.path(), &mut Cache::default());
    assert!(!done.left, "{done:?}");
    for file in [ONE, ".claude/file-history/aaaa/1@v1"] {
        let after = text(home.path(), file);
        assert!(lines.iter().all(|l| !after.contains(l)), "{file}: {after}");
        assert!(after.contains("PRIVATE"), "{after}");
    }
    assert!(text(home.path(), ONE).lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()));
}

#[test]
fn a_short_password_is_only_overwritten_where_it_is_one() {
    let home = tempfile::tempdir().unwrap();
    let said = format!("postgres://me:{}@db.internal.io/x, and the word q7Rm2x alone", "q7Rm2x");
    write(home.path(), ONE, &record("2026-03-01", &said));
    let done = remove_it(home.path(), &mut Cache::default());
    assert_eq!((done.places, done.left), (1, false));
    assert!(text(home.path(), ONE).contains("me:******@db.internal.io/x, and the word q7Rm2x alone"));
}

#[test]
fn a_file_that_cannot_be_written_is_told() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ONE, &record("2026-03-01", &token()));
    fs::set_permissions(home.path().join(ONE), fs::Permissions::from_mode(0o400)).unwrap();
    let done = remove_it(home.path(), &mut Cache::default());
    assert_eq!((done.places, done.failed.len(), done.left), (0, 1, true));
    assert!(remove(home.path(), &[], &mut Cache::default(), "conversation-none").is_err());
}

#[test]
fn a_compressed_conversation_is_read_and_written_anew() {
    let home = tempfile::tempdir().unwrap();
    let (token, file) = (token(), ".codex/sessions/2026/03/01/rollout-a.jsonl.zst");
    let text = record("2026-03-01", "hello") + &record("2026-03-02", &token);
    let path = home.path().join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, zstd::encode_all(text.as_bytes(), 0).unwrap()).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut cache = Cache::default();
    let out = look(home.path(), &mut cache);
    assert_eq!((out.leaks[0].spots[0].agent, out.leaks[0].spots[0].line), ("Codex", 2));

    let removed = remove_it(home.path(), &mut cache);
    assert_eq!((removed.places, removed.files, removed.left), (1, 1, false), "{:?}", removed.failed);
    let after = String::from_utf8(zstd::decode_all(fs::File::open(&path).unwrap()).unwrap()).unwrap();
    assert_eq!(after, text.replace(&token, &"*".repeat(token.len())));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

/// A database that stays open, as that of a running agent, with what is written still in its log.
fn database(home: &Path, file: &str, schema: &str) -> rusqlite::Connection {
    let path = home.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).unwrap();
    db.execute_batch(schema).unwrap();
    db
}

/// Every byte of the database and of the files that SQLite keeps beside it.
fn bytes_of(home: &Path, file: &str) -> Vec<u8> {
    ["", "-wal", "-journal"].iter().flat_map(|end| fs::read(home.join(format!("{file}{end}"))).unwrap_or_default()).collect()
}

fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

#[test]
fn a_secret_is_taken_out_of_a_database_and_of_its_log() {
    let home = tempfile::tempdir().unwrap();
    let (token, file) = (token(), ".local/share/opencode/opencode.db");
    let db = database(
        home.path(),
        file,
        "CREATE TABLE session (id TEXT PRIMARY KEY, directory TEXT, time_created INTEGER);
         CREATE TABLE part (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
         CREATE TABLE account (id TEXT, access_token TEXT);",
    );
    let said = json!({ "text": format!("use {token} now") }).to_string();
    db.execute("INSERT INTO part VALUES ('p1', 'ses_1', 1772445600000, ?1)", [&said]).unwrap();
    db.execute("INSERT INTO account VALUES ('a', ?1)", [format!("{token}-login")]).unwrap();
    assert!(holds(&bytes_of(home.path(), file), &said));

    let mut cache = Cache::default();
    let out = look(home.path(), &mut cache);
    let spot = &out.leaks[0].spots[0];
    assert_eq!((out.leaks[0].times, spot.agent, spot.line, spot.day.as_deref()), (1, "opencode", 0, Some("2026-03-02")));

    let removed = remove_it(home.path(), &mut cache);
    assert_eq!((removed.places, removed.files, removed.left), (1, 1, false), "{:?}", removed.failed);
    let after: String = db.query_row("SELECT data FROM part", [], |r| r.get(0)).unwrap();
    assert_eq!(after, said.replace(&token, &"*".repeat(token.len())));
    // The login of the agent is its own, and stays.
    let login: String = db.query_row("SELECT access_token FROM account", [], |r| r.get(0)).unwrap();
    assert_eq!(login, format!("{token}-login"));
    drop(db);
    assert!(!holds(&bytes_of(home.path(), file), &said));
}

#[test]
fn compressed_rows_are_unpacked_and_packed_again() {
    let home = tempfile::tempdir().unwrap();
    let (token, file) = (token(), "Library/Application Support/Zed/threads/threads.db");
    let db = database(home.path(), file, "CREATE TABLE threads (id TEXT PRIMARY KEY, updated_at TEXT, data_type TEXT, data BLOB)");
    let thread = json!({ "messages": [format!("here is {token}")] }).to_string();
    let packed = zstd::encode_all(thread.as_bytes(), 0).unwrap();
    db.execute("INSERT INTO threads VALUES ('t1', '2026-03-01T10:00:00Z', 'zstd', ?1)", [&packed]).unwrap();

    let mut cache = Cache::default();
    let out = look(home.path(), &mut cache);
    assert_eq!((out.leaks[0].spots[0].agent, out.leaks[0].spots[0].day.as_deref()), ("Zed", Some("2026-03-01")));

    let removed = remove_it(home.path(), &mut cache);
    assert_eq!((removed.places, removed.left), (1, false), "{:?}", removed.failed);
    let after: Vec<u8> = db.query_row("SELECT data FROM threads", [], |r| r.get(0)).unwrap();
    let after = String::from_utf8(zstd::decode_all(after.as_slice()).unwrap()).unwrap();
    assert_eq!(after, thread.replace(&token, &"*".repeat(token.len())));
}

#[test]
fn a_database_that_another_is_writing_to_is_told_and_left() {
    let home = tempfile::tempdir().unwrap();
    let (token, file) = (token(), "Library/Application Support/Cursor/User/globalStorage/state.vscdb");
    let db = database(home.path(), file, "CREATE TABLE cursorDiskKV (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)");
    db.execute("INSERT INTO cursorDiskKV VALUES ('bubbleId:c1:m1', ?1)", [token.as_bytes()]).unwrap();
    let mut cache = Cache::default();
    assert_eq!(look(home.path(), &mut cache).leaks[0].spots[0].agent, "Cursor");

    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let removed = remove_it(home.path(), &mut cache);
    assert_eq!((removed.places, removed.left), (0, true));
    assert_eq!(removed.failed[0].why, "The database is in use. Quit the agent and try again.");
    db.execute_batch("ROLLBACK").unwrap();
    assert_eq!(remove_it(home.path(), &mut cache).places, 1);
}

#[test]
fn what_is_new_in_the_log_of_a_database_is_read() {
    let home = tempfile::tempdir().unwrap();
    let db = database(home.path(), ".codex/logs_2.sqlite", "CREATE TABLE logs (thread_id TEXT, body TEXT)");
    let mut cache = Cache::default();
    assert!(look(home.path(), &mut cache).leaks.is_empty());
    db.execute("INSERT INTO logs VALUES ('t', ?1)", [token()]).unwrap();
    assert_eq!(look(home.path(), &mut cache).leaks.len(), 1);
}

#[test]
fn logins_beside_the_transcripts_of_cursor_are_left_alone() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".cursor/projects/work-harbor/mcp-auth.json", &token());
    write(home.path(), ".cursor/projects/work-harbor/agent-transcripts/c1/c1.jsonl", &record("2026-03-01", &token()));
    let out = look(home.path(), &mut Cache::default());
    let spots = &out.leaks[0].spots;
    assert_eq!((out.files, spots.len()), (1, 1), "{spots:?}");
}

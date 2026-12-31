//! Codex keeps a file of JSON lines for each conversation, whose first line says where it worked. After a week it
//! compresses them, and those are told as unread.

use super::{Agent, Store, file_name};

pub const CODEX: Agent = Agent {
    title: "Codex",
    stores: &[
        Store { path: ".codex/sessions", conversation: file_name },
        Store { path: ".codex/archived_sessions", conversation: file_name },
        Store::records(".codex/history.jsonl"),
        Store::records(".codex/shell_snapshots"),
    ],
    session: &["/session_id"],
    folder: &["/payload/cwd"],
    time: &["/timestamp"],
};

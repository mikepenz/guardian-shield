//! opencode keeps conversations in a database, and what tools printed in files. Its logins are in a file of their own,
//! which is no conversation.

use super::{Agent, Store, format::Database};

/// Of both of its major versions.
const CONVERSATIONS: Database = Database(&[
    "session",
    "message",
    "part",
    "todo",
    "session_v2",
    "session_message",
    "session_part",
    "session_inbox",
    "session_asset",
    "tool_blob",
    "tool_state",
    "instruction_entry",
    "instruction_blob",
    "blob",
    "event",
]);

pub const OPENCODE: Agent = Agent {
    title: "opencode",
    stores: &[
        Store::records(".local/share/opencode/opencode.db").database(&CONVERSATIONS),
        Store::records(".local/share/opencode/storage"),
        Store::records(".local/share/opencode/tool-output"),
        Store::records(".local/share/opencode/log"),
        Store::records(".local/state/opencode/prompt-history.jsonl"),
    ],
    session: &["/sessionID"],
    folder: &["/directory"],
    time: &[],
};

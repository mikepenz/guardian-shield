//! Cursor keeps conversations, with copies of the files they changed, in databases of its editor, and those of its
//! command line as lines of JSON.

use super::{Agent, Store, file_name, format::Database};
use std::path::Path;

/// The table of the conversations. The other one of the global database holds the login of Cursor.
const CONVERSATIONS: Database = Database(&["cursorDiskKV"]);
/// A folder's own database has no login, and older versions kept conversations in its settings.
const OF_A_FOLDER: Database = Database(&["cursorDiskKV", "ItemTable"]);
/// One conversation of its command line, a part to a row.
const OF_A_CHAT: Database = Database(&["blobs", "meta"]);

pub const CURSOR: Agent = Agent {
    title: "Cursor",
    stores: &[
        Store::records("Library/Application Support/Cursor/User/globalStorage/state.vscdb").database(&CONVERSATIONS),
        Store::records("Library/Application Support/Cursor/User/workspaceStorage")
            .database(&OF_A_FOLDER)
            .only(|file| file.ends_with("state.vscdb")),
        Store::new(".cursor/chats", of_chat).database(&OF_A_CHAT).only(|file| file.ends_with("store.db")),
        // Beside what was said and done, a project's folder holds logins of MCP servers, which are left alone.
        Store::new(".cursor/projects", of_transcript).only(said_or_done),
        Store::new(".cursor/prompt_history.json", file_name),
    ],
    session: &["/composerId"],
    folder: &[],
    time: &["/createdAt"],
};

fn said_or_done(below: &Path) -> bool {
    let kind = below.components().nth(1).and_then(|p| p.as_os_str().to_str());
    matches!(kind, Some("agent-transcripts" | "agent-tools" | "terminals"))
}

/// `<workspace>/<id>/store.db`
fn of_chat(below: &Path) -> Option<String> {
    Some(below.components().nth(1)?.as_os_str().to_str()?.to_owned())
}

/// `<project>/agent-transcripts/<id>/…`
fn of_transcript(below: &Path) -> Option<String> {
    let mut parts = below.components().skip(1).filter_map(|p| p.as_os_str().to_str());
    let (kind, name) = (parts.next()?, parts.next()?);
    (kind == "agent-transcripts").then(|| name.split('.').next().unwrap_or(name).to_owned())
}

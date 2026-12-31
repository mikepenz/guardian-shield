//! Zed keeps the conversations of its agent compressed in a database, and older ones as files.

use super::{Agent, Store, file_name, format::Database};

pub const ZED: Agent = Agent {
    title: "Zed",
    stores: &[
        Store::records("Library/Application Support/Zed/threads/threads.db").database(&Database(&["threads"])),
        Store::new(".config/zed/conversations", file_name),
        Store::records("Library/Logs/Zed"),
    ],
    session: &[],
    folder: &[],
    time: &["/updated_at"],
};

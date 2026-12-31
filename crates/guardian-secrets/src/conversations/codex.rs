//! Codex keeps a file of JSON lines for each conversation, whose first line says where it worked. After a week it
//! compresses them. Its databases hold parts of them again, and what was logged while they ran.

use super::{Agent, Store, file_name, format::Database};

const MEMORIES: Database = Database(&["stage1_outputs"]);

pub const CODEX: Agent = Agent {
    title: "Codex",
    stores: &[
        Store::new(".codex/sessions", file_name),
        Store::new(".codex/archived_sessions", file_name),
        Store::records(".codex/history.jsonl"),
        Store::records(".codex/shell_snapshots"),
        Store::records(".codex/state_5.sqlite").database(&Database(&["threads", "agent_jobs", "agent_job_items"])),
        Store::records(".codex/thread_history_1.sqlite").database(&Database(&["thread_turns", "thread_items", "thread_realtime_items"])),
        Store::records(".codex/logs_2.sqlite").database(&Database(&["logs"])),
        Store::records(".codex/memories_1.sqlite").database(&MEMORIES),
        Store::records(".codex/memories_v2_1.sqlite").database(&MEMORIES),
        Store::records(".codex/goals_1.sqlite").database(&Database(&["thread_goals"])),
        Store::records(".codex/queue_1.sqlite").database(&Database(&["queued_items", "queued_thread_revisions"])),
    ],
    session: &["/session_id"],
    folder: &["/payload/cwd"],
    time: &["/timestamp"],
};

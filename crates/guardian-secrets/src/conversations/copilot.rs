//! GitHub Copilot CLI keeps a folder for each conversation, and the first line of its events says where it worked.

use super::{Agent, Store, first_part};

pub const COPILOT: Agent = Agent {
    title: "Copilot CLI",
    stores: &[Store { path: ".copilot/session-state", conversation: first_part }, Store::records(".copilot/logs")],
    session: &[],
    folder: &["/data/context/cwd"],
    time: &["/timestamp"],
};

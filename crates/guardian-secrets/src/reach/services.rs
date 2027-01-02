//! Paid services, and whatever no other file names.

use super::{Entry, Rank};

pub const ALL: &[Entry] = &[
    Entry::new(
        "agents",
        Rank::Paid,
        "Coding agents and AI services",
        "In the console of each service, delete API keys and sign out other sessions.",
        "Usage and bills that you don’t recognise.",
    )
    .at(&[".claude", ".codex", ".gemini", ".cursor"]),
    Entry::new(
        "rest",
        Rank::Rest,
        "Whatever else was on this Mac",
        "This list is not complete. Think of `.env` files, notes, downloads, chats and command histories, and replace what they held.",
        "Anything that looks unfamiliar in the accounts concerned.",
    )
    .always(),
    Entry::new(
        "netrc",
        Rank::Rest,
        "Logins in .netrc",
        "Change each password or token that the file holds.",
        "The sign-ins of each host that it names.",
    )
    .at(&[".netrc"]),
];

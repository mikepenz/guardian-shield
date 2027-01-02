//! pip and uv. Publishing to PyPI has a source of its own.

use super::{
    Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;

pub const PIP: Tool = Tool::new(
    "pip",
    "pip",
    &[Place::File(".config/pip/pip.conf"), Place::File(".pip/pip.conf"), Place::File("Library/Application Support/pip/pip.conf")],
    settings,
    &[(
        "Take the login out of the address. pip can get it from the keychain of macOS with the `keyring` program, which has to be installed.",
        Some("pip config set global.keyring-provider subprocess"),
    )],
    "On the server of the index, make a new token or password, put it into the item and remove the old one.",
).ranked(Rank::Publish);

pub const UV: Tool = Tool::new(
    "uv",
    "uv",
    &[Place::File(".local/share/uv/credentials/credentials.toml")],
    settings,
    &[(
        "uv can keep logins in the keychain of macOS, which is still a preview. Set this in your shell profile and sign in again with `uv auth login`.",
        Some("export UV_PREVIEW_FEATURES=native-auth"),
    )],
    "On the server of the index, make a new token or password, put it into the item and remove the old one.",
).ranked(Rank::Publish);

//! Composer, the package manager of PHP.

use super::{
    Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;

fn is_auth(name: &str) -> bool {
    name == "auth.json"
}

pub const COMPOSER: Tool = Tool::new(
    "composer",
    "Composer",
    &[Place::File(".composer/auth.json"), Place::File(".config/composer/auth.json"), Place::InProjects(is_auth)],
    settings,
    &[(
        "Composer also takes the whole of this file from the variable `COMPOSER_AUTH`. Keep it in the password manager and give it that way.",
        None,
    )],
    "On the server of the repository, make a new token or password, put it into the item and revoke the old one.",
).ranked(Rank::Publish);

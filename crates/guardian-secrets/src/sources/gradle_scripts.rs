//! Gradle's init scripts, where passwords of repositories are written into code.

use super::{Hit, Place, tool::Tool};
use crate::reach::Rank;
use crate::{Kind, named};

fn read(text: &str) -> Vec<Hit> {
    named::find("init.gradle", text)
        .into_iter()
        .map(|n| {
            let line = text[..n.at].bytes().filter(|&b| b == b'\n').count() + 1;
            let kind = if n.password { Kind::Password } else { Kind::Secret };
            Hit::new(line, n.name, kind, &text[n.value])
        })
        .collect()
}

pub const GRADLE_SCRIPTS: Tool = Tool::new(
    "gradle-init",
    "Gradle init script",
    &[Place::FilesIn(".gradle/init.d")],
    read,
    &[(
        "A script can read a variable instead: `providers.environmentVariable(\"NAME\")`. Give the variable from the password manager.",
        None,
    )],
    "Where the secret was issued, make a new one, put it into the item and revoke the old one.",
)
.ranked(Rank::Publish);

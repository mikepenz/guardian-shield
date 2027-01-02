//! Yarn and Bun. npm has a source of its own.

use super::{
    Hit, Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;
use crate::{Kind, parse, values};

/// Also the login that Yarn keeps under a name that does not say so.
fn with_ident(text: &str) -> Vec<Hit> {
    let mut hits = settings(text);
    for pair in parse::pairs(text).into_iter().filter(|p| p.name == "npmAuthIdent" && values::is_real(&p.value)) {
        hits.push(Hit::new(pair.line, &pair.name, Kind::Password, &pair.value));
    }
    hits
}

fn is_yarnrc(name: &str) -> bool {
    name == ".yarnrc.yml"
}

pub const YARN: Tool = Tool::new(
    "yarn",
    "Yarn",
    &[Place::File(".yarnrc.yml"), Place::InProjects(is_yarnrc)],
    with_ident,
    &[("Yarn fills in variables. Put this in place of the value.", Some("npmAuthToken: \"${NPM_TOKEN}\""))],
    "On the website of the registry, make a new token, put it into the item and delete the old one.",
)
.ranked(Rank::Publish);

fn is_bunfig(name: &str) -> bool {
    matches!(name, "bunfig.toml" | ".bunfig.toml")
}

pub const BUN: Tool = Tool::new(
    "bun",
    "Bun",
    &[Place::File(".bunfig.toml"), Place::File(".config/.bunfig.toml"), Place::InProjects(is_bunfig)],
    settings,
    &[("Bun fills in variables. Put this in place of the value.", Some("token = \"$NPM_TOKEN\""))],
    "On the website of the registry, make a new token, put it into the item and delete the old one.",
)
.ranked(Rank::Publish);

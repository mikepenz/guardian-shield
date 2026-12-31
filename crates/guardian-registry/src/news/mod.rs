//! Feeds of what happened out in the world: attacks, breaches and problems in software. None of them says anything about
//! what may be downloaded. Each is off until a person turns it on, and each has a module of its own that says everything
//! about it: where it is, how often to ask and how to read it.
//!
//! What a feed says was written by strangers. Only one line and a short text are kept, without control characters, and no
//! address from it is used: the page about an item is made from its key.

mod hibp;
mod pwnwatch;

pub trait Feed: Sync {
    /// Stable key for the database and the settings. Never change it after release.
    fn id(&self) -> &'static str;
    /// Name shown to people.
    fn name(&self) -> &'static str;
    /// What turning it on gives, for a person.
    fn what(&self) -> &'static str;
    fn url(&self) -> &'static str;
    /// For a server that does not say whether its list changed: an address with a small answer that changes when the list
    /// does.
    fn latest(&self) -> Option<&'static str> {
        None
    }
    /// Seconds between two questions.
    fn interval(&self) -> i64;
    /// `None` if this is not the list, so that what is already known stays.
    fn parse(&self, body: &[u8]) -> Option<Vec<Item>>;
    /// The page about one item, for people.
    fn page(&self, key: &str) -> String;
}

pub const ALL: &[&dyn Feed] = &[&pwnwatch::PwnWatch, &hibp::Hibp];

pub fn by_id(id: &str) -> Option<&'static dyn Feed> {
    ALL.iter().copied().find(|f| f.id() == id)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A problem in software that people run.
    Software,
    /// Something happened to a company or service.
    Breach,
    /// Malicious packages, hijacked releases and the like.
    SupplyChain,
    /// Accounts of a service that were leaked.
    Accounts,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Software, Self::Breach, Self::SupplyChain, Self::Accounts];

    pub fn id(self) -> &'static str {
        match self {
            Self::Software => "software",
            Self::Breach => "breach",
            Self::SupplyChain => "supply-chain",
            Self::Accounts => "accounts",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Tells it apart from the other items of its feed. Letters, digits and `-._` only.
    pub key: String,
    pub kind: Kind,
    /// The day it happened or was added, such as `2026-12-31`.
    pub day: String,
    /// From 0 for unrated to 4 for critical.
    pub severity: u8,
    /// The product or company it is about.
    pub subject: String,
    pub title: String,
    pub summary: String,
    pub cves: Vec<String>,
}

/// The longest one line, and the longest short text, that is kept.
const LINE: usize = 200;
const SUMMARY: usize = 600;

fn short(text: &str, longest: usize) -> String {
    let spaced = text.trim().chars().map(|c| if c.is_whitespace() { ' ' } else { c });
    spaced.filter(|c| !c.is_control()).take(longest).collect()
}

fn is_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 120 && !key.starts_with('.') && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
}

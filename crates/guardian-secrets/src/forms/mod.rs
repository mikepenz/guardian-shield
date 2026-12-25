//! Secrets that can be told by their form alone, one file for each issuer. To add one, write that file and name it in
//! `ALL`. Nothing is ever sent anywhere to ask whether one is real.

mod anthropic;
mod aws;
mod crates_io;
mod github;
mod gitlab;
mod google;
mod npm;
mod openai;
mod private_key;
mod pypi;
mod slack;
mod stripe;

/// Something in a text that has the form of a secret.
pub struct Match {
    /// Where it starts.
    pub at: usize,
    pub kind: &'static str,
    /// Never print this. See [`Match::hint`].
    pub secret: String,
    /// The public start of this sort of token.
    pub prefix: &'static str,
    /// Sure enough to stop a commit. Otherwise it is only worth a warning.
    pub sure: bool,
}

impl Match {
    /// Enough for a person to know which one is meant, and no more.
    pub fn hint(&self) -> String {
        // Only long random strings can give away their end.
        let random = &self.secret[self.prefix.len().min(self.secret.len())..];
        let end = if random.len() >= 20 && !self.prefix.is_empty() { random.get(random.len() - 4..).unwrap_or_default() } else { "" };
        if self.prefix.is_empty() { String::new() } else { format!("{}…{end}", self.prefix) }
    }
}

type Form = fn(&str, &mut Vec<Match>);

const ALL: &[Form] = &[github::find, npm::find, gitlab::find, pypi::find, crates_io::find, slack::find, stripe::find, aws::find, anthropic::find, openai::find, google::find, private_key::find];

/// Every secret of a known form, in the order of the text. One is told only once.
pub fn find(text: &str) -> Vec<Match> {
    let mut found = Vec::new();
    ALL.iter().for_each(|form| form(text, &mut found));
    found.sort_by_key(|m| (m.at, !m.sure));
    found.dedup_by_key(|m| m.at);
    found
}

fn is_alphanumeric(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

/// Letters, digits, `_` and `-`.
fn is_url_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// A filled-in example rather than a secret.
fn is_filler(random: &str) -> bool {
    let mut seen = [false; 256];
    random.bytes().for_each(|b| seen[b as usize] = true);
    seen.iter().filter(|s| **s).count() < 6 || ["EXAMPLE", "XXXXXX", "xxxxxx"].iter().any(|f| random.contains(f))
}

/// A kind of token that starts with a fixed word and goes on with a run of certain characters.
struct Token {
    kind: &'static str,
    prefixes: &'static [&'static str],
    body: fn(u8) -> bool,
    /// Whether what follows the prefix has the right length and makeup. `None` if not, else whether it is sure.
    judge: fn(&str) -> Option<bool>,
}

impl Token {
    fn find(&self, text: &str, found: &mut Vec<Match>) {
        for &prefix in self.prefixes {
            for (at, _) in text.match_indices(prefix) {
                // In the middle of a word it is something else.
                if at > 0 && text.as_bytes()[at - 1].is_ascii_alphanumeric() {
                    continue;
                }
                let after = &text[at + prefix.len()..];
                let length = after.bytes().position(|b| !(self.body)(b)).unwrap_or(after.len());
                let random = &after[..length];
                if let Some(sure) = (self.judge)(random).filter(|_| !is_filler(random)) {
                    found.push(Match { at, kind: self.kind, secret: text[at..at + prefix.len() + length].to_owned(), prefix, sure });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

//! A place whose entry only declares where a tool keeps its settings, how they are read and where a secret belongs
//! instead. A tool that needs steps of its own has a source of its own.

use super::{Hit, Place, Source};
use crate::{
    Finding, files, parse,
    plan::{Step, Vault},
    values,
};

pub struct Tool {
    id: &'static str,
    title: &'static str,
    places: &'static [Place],
    read: fn(&str) -> Vec<Hit>,
    /// Where the secret belongs instead: a sentence and maybe a line to copy.
    instead: &'static [(&'static str, Option<&'static str>)],
    rotate: &'static str,
    removal: Option<(&'static str, &'static str)>,
    limit: u64,
    signs_out: bool,
}

impl Tool {
    pub const fn new(
        id: &'static str,
        title: &'static str,
        places: &'static [Place],
        read: fn(&str) -> Vec<Hit>,
        instead: &'static [(&'static str, Option<&'static str>)],
        rotate: &'static str,
    ) -> Self {
        Self { id, title, places, read, instead, rotate, removal: None, limit: files::MAX_SIZE, signs_out: false }
    }
    /// For a tool whose lines to copy under `instead` sign out or revoke.
    pub const fn signing_out(mut self) -> Self {
        self.signs_out = true;
        self
    }
    /// For files that only grow.
    pub const fn large(mut self) -> Self {
        self.limit = files::MAX_LOG;
        self
    }
    /// What to do with a secret that only its form gave away, and a line to copy.
    pub const fn removing(mut self, text: &'static str, copy: &'static str) -> Self {
        self.removal = Some((text, copy));
        self
    }
}

/// Settings of tools call many things keys that open nothing, and hold sentences next to their values.
fn is_worth_judging(pair: &parse::Pair) -> bool {
    let name = pair.name.to_ascii_lowercase();
    if name == "key" || ["public", "publishable", "fingerprint"].iter().any(|w| name.contains(w)) {
        return false;
    }
    pair.value.starts_with("-----BEGIN")
        || name == "authorization"
        || (!pair.value.starts_with("arn:") && !pair.value.contains(char::is_whitespace))
}

/// What the names of the settings give away.
pub fn settings(text: &str) -> Vec<Hit> {
    let pairs = parse::pairs(text).into_iter().filter(is_worth_judging);
    pairs.filter_map(|p| values::judge(&p.name, &p.value).map(|(kind, secret)| Hit::new(p.line, &p.name, kind, secret))).collect()
}

/// Nothing by name: only the forms of tokens and keys tell anything.
pub fn by_form_only(_: &str) -> Vec<Hit> {
    Vec::new()
}

impl Source for Tool {
    fn id(&self) -> &'static str {
        self.id
    }
    fn title(&self) -> &'static str {
        self.title
    }
    fn places(&self) -> &'static [Place] {
        self.places
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        Ok((self.read)(text))
    }
    fn limit(&self) -> u64 {
        self.limit
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let item = vault.item(&[self.id, finding.project(), &finding.key]);
        let mut steps = vec![vault.store(&item, &format!("the value of `{}`", finding.key))];
        steps.extend(self.instead.iter().map(|&(text, copy)| match copy {
            Some(copy) if self.signs_out => Step::copy(text, copy).ending_access(),
            Some(copy) => Step::copy(text, copy),
            None => Step::say(text),
        }));
        steps.push(Step::say(format!("Delete the secret from {}.", finding.file.display())));
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(self.rotate)
    }
    fn removal(&self, finding: &Finding) -> Step {
        match self.removal {
            Some((text, copy)) => Step::copy(text, copy),
            None => super::take_out(finding),
        }
    }
}

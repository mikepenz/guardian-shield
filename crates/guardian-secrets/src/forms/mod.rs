//! Secrets that can be told by their form alone, one file for each issuer, which only declares its forms. To add one,
//! write that file and name it in `ALL`. The text is read once for the fixed parts of all of them. Nothing is ever
//! sent anywhere to ask whether one is real.

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use std::sync::LazyLock;

mod age;
mod anthropic;
mod atlassian;
mod aws;
mod azure;
mod baseten;
mod buildkite;
mod cerebras;
mod circleci;
mod cloudflare;
mod connection;
mod contentful;
mod crates_io;
mod databricks;
mod datadog;
mod deepseek;
mod digitalocean;
mod discord;
mod docker;
mod doppler;
mod e2b;
mod elevenlabs;
mod figma;
mod firecrawl;
mod fly;
mod github;
mod gitlab;
mod google;
mod grafana;
mod groq;
mod heroku;
mod huggingface;
mod jetbrains;
mod jwt;
mod langfuse;
mod langsmith;
mod linear;
mod mailchimp;
mod mailgun;
mod mapbox;
mod neon;
mod netlify;
mod newrelic;
mod notion;
mod npm;
mod nuget;
mod nvidia;
mod onepassword;
mod openai;
mod openrouter;
mod perplexity;
mod pinecone;
mod plaid;
mod planetscale;
mod posthog;
mod postman;
mod private_key;
mod pulumi;
mod pypi;
mod render;
mod replicate;
mod resend;
mod rubygems;
mod sendgrid;
mod sentry;
mod shopify;
mod slack;
mod sourcegraph;
mod square;
mod storyblok;
mod stripe;
mod supabase;
mod tailscale;
mod tavily;
mod telegram;
mod terraform;
mod together;
mod twilio;
mod vault;
mod vercel;
mod wandb;
mod xai;

/// The best known first: the app names the first few.
const ALL: &[Issuer] = &[
    github::ISSUER,
    aws::ISSUER,
    openai::ISSUER,
    anthropic::ISSUER,
    google::ISSUER,
    slack::ISSUER,
    stripe::ISSUER,
    gitlab::ISSUER,
    azure::ISSUER,
    npm::ISSUER,
    pypi::ISSUER,
    crates_io::ISSUER,
    rubygems::ISSUER,
    nuget::ISSUER,
    docker::ISSUER,
    cloudflare::ISSUER,
    atlassian::ISSUER,
    buildkite::ISSUER,
    circleci::ISSUER,
    sourcegraph::ISSUER,
    digitalocean::ISSUER,
    heroku::ISSUER,
    fly::ISSUER,
    vercel::ISSUER,
    netlify::ISSUER,
    supabase::ISSUER,
    planetscale::ISSUER,
    neon::ISSUER,
    databricks::ISSUER,
    pulumi::ISSUER,
    terraform::ISSUER,
    vault::ISSUER,
    doppler::ISSUER,
    onepassword::ISSUER,
    tailscale::ISSUER,
    openrouter::ISSUER,
    huggingface::ISSUER,
    replicate::ISSUER,
    groq::ISSUER,
    xai::ISSUER,
    perplexity::ISSUER,
    langsmith::ISSUER,
    langfuse::ISSUER,
    elevenlabs::ISSUER,
    nvidia::ISSUER,
    cerebras::ISSUER,
    tavily::ISSUER,
    pinecone::ISSUER,
    wandb::ISSUER,
    together::ISSUER,
    e2b::ISSUER,
    baseten::ISSUER,
    linear::ISSUER,
    notion::ISSUER,
    figma::ISSUER,
    postman::ISSUER,
    sentry::ISSUER,
    datadog::ISSUER,
    newrelic::ISSUER,
    grafana::ISSUER,
    posthog::ISSUER,
    sendgrid::ISSUER,
    resend::ISSUER,
    shopify::ISSUER,
    square::ISSUER,
    plaid::ISSUER,
    discord::ISSUER,
    contentful::ISSUER,
    mapbox::ISSUER,
    telegram::ISSUER,
    twilio::ISSUER,
    mailgun::ISSUER,
    mailchimp::ISSUER,
    deepseek::ISSUER,
    firecrawl::ISSUER,
    jetbrains::ISSUER,
    render::ISSUER,
    storyblok::ISSUER,
    private_key::ISSUER,
    age::ISSUER,
    connection::ISSUER,
    jwt::ISSUER,
];

/// What one file declares: the secrets of one service, or of one sort that belongs to none.
struct Issuer {
    /// The service, as the app names it. Empty for a sort that belongs to none.
    name: &'static str,
    /// Whether one of its forms can stop a commit.
    stops: bool,
    forms: &'static [Form],
}

impl Issuer {
    const fn stops(name: &'static str, forms: &'static [Form]) -> Self {
        Self { name, stops: true, forms }
    }
    const fn warns(name: &'static str, forms: &'static [Form]) -> Self {
        Self { name, stops: false, forms }
    }
}

struct Form {
    kind: &'static str,
    /// Fixed texts of which one is part of every such secret.
    marks: &'static [&'static str],
    read: Read,
}

enum Read {
    /// The mark is the start of a token, which goes on with a run of certain characters.
    Token(fn(u8) -> bool, fn(&Token) -> Option<bool>),
    /// The file reads what is around the mark itself. It gets the text, where the mark is, and the mark.
    Around(fn(&str, usize, &'static str) -> Option<Found>),
}

impl Form {
    /// `judge` says whether what follows has the right length and makeup: `None` if not, else whether it is sure.
    const fn token(kind: &'static str, marks: &'static [&'static str], body: fn(u8) -> bool, judge: fn(&Token) -> Option<bool>) -> Self {
        Self { kind, marks, read: Read::Token(body, judge) }
    }
    const fn around(kind: &'static str, marks: &'static [&'static str], read: fn(&str, usize, &'static str) -> Option<Found>) -> Self {
        Self { kind, marks, read: Read::Around(read) }
    }
}

/// A token as it stands in the text.
struct Token<'a> {
    start: &'static str,
    /// What follows the start.
    rest: &'a str,
    before: Option<u8>,
}

impl Token<'_> {
    /// Not joined to a word before it, for starts that are short enough to end one.
    fn alone(&self) -> bool {
        !matches!(self.before, Some(b'_' | b'-'))
    }
}

/// What a file found around its mark.
struct Found {
    at: usize,
    secret: String,
    prefix: &'static str,
    sure: bool,
}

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

/// Every mark of every form, ready to be looked for together.
struct Engine {
    marks: AhoCorasick,
    of: Vec<(&'static Form, &'static str)>,
}

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let of: Vec<_> = ALL.iter().flat_map(|i| i.forms).flat_map(|f| f.marks.iter().map(move |&m| (f, m))).collect();
    let marks = AhoCorasick::builder().kind(Some(AhoCorasickKind::DFA)).build(of.iter().map(|o| o.1)).expect("the marks are few and short");
    Engine { marks, of }
});

/// Every secret of a known form, in the order of the text. One stretch of it is told only once.
pub fn find(text: &str) -> Vec<Match> {
    let engine = &*ENGINE;
    let mut found: Vec<Match> = Vec::new();
    // Some marks start with others, so they may overlap.
    for hit in engine.marks.find_overlapping_iter(text) {
        // Inside one that already stops the commit there is nothing more to tell, and to read it again costs time.
        if found.last().is_some_and(|m| m.sure && (m.at..m.at + m.secret.len()).contains(&hit.start())) {
            continue;
        }
        let (form, mark) = engine.of[hit.pattern().as_usize()];
        let one = match form.read {
            Read::Token(body, judge) => token(text, hit.start(), mark, body, judge),
            Read::Around(read) => read(text, hit.start(), mark),
        };
        if let Some(f) = one {
            keep(&mut found, Match { at: f.at, kind: form.kind, secret: f.secret, prefix: f.prefix, sure: f.sure });
        }
    }
    // Marks are met by where they end, and what they stand for may start before them.
    found.sort_by_key(|m| (m.at, !m.sure));
    let mut told = Vec::with_capacity(found.len());
    found.into_iter().for_each(|m| keep(&mut told, m));
    told
}

/// Adds `new`, unless it overlaps the last one. Of the two the surer stays, else the one that starts first.
fn keep(told: &mut Vec<Match>, new: Match) {
    let end = |m: &Match| m.at + m.secret.len().max(1);
    match told.last_mut() {
        Some(last) if new.at < end(last) && last.at < end(&new) => {
            if (new.sure, last.at) > (last.sure, new.at) {
                *last = new;
            }
        }
        _ => told.push(new),
    }
}

/// The services that are known, and whether something of each can stop a commit.
pub fn services() -> impl Iterator<Item = (&'static str, bool)> {
    ALL.iter().filter(|i| !i.name.is_empty()).map(|i| (i.name, i.stops))
}

/// The start of a sort of token that `value` begins with, the longest one.
pub(crate) fn start(value: &str) -> Option<&'static str> {
    let starts = ENGINE.of.iter().filter(|(f, m)| matches!(f.read, Read::Token(..)) && value.starts_with(m));
    starts.map(|o| o.1).max_by_key(|m| m.len())
}

fn token(text: &str, at: usize, start: &'static str, body: fn(u8) -> bool, judge: fn(&Token) -> Option<bool>) -> Option<Found> {
    if !begins(text, at) {
        return None;
    }
    let rest = upto(text, at + start.len(), body, TOKEN);
    let sure = judge(&Token { start, rest, before: at.checked_sub(1).map(|i| text.as_bytes()[i]) })?;
    (!is_filler(rest)).then(|| Found { at, secret: text[at..at + start.len() + rest.len()].to_owned(), prefix: start, sure })
}

/// Whether a token can start here: not in the middle of a word, unless what is before it is a written-out line end or
/// another character, as `\n` or `%3D`. Nor in the middle of encoded data, such as a picture, which holds every short
/// start sooner or later.
pub(crate) fn begins(text: &str, at: usize) -> bool {
    let hex = |digits: &[u8]| digits.iter().all(u8::is_ascii_hexdigit);
    match &text.as_bytes()[..at] {
        [] => true,
        [.., b'\\', b'n' | b't' | b'r'] => true,
        [.., b'%', a, b] if hex(&[*a, *b]) => true,
        [.., b'\\', b'u', a, b, c, d] if hex(&[*a, *b, *c, *d]) => true,
        [before @ .., b'+' | b'/'] => !is_encoded(before),
        [.., b] => !b.is_ascii_alphanumeric(),
    }
}

/// Whether this ends in a long run of base64. Paths and addresses have a `.`, `-`, `_` or `:` long before that.
pub(crate) fn is_encoded(before: &[u8]) -> bool {
    const RUN: usize = 100;
    before.len() >= RUN && before[before.len() - RUN..].iter().all(|&b| is_base64(b))
}

// How far a form reads from its mark. Bounds the work where many marks share one long line.
const TOKEN: usize = 1024;
/// For what has more parts than a token, such as signed data.
const AHEAD: usize = 4096;
const BEHIND: usize = 512;

/// The characters from `from` on that `body` accepts, `most` of them at most.
fn upto(text: &str, from: usize, body: fn(u8) -> bool, most: usize) -> &str {
    let after = text.as_bytes().get(from..).unwrap_or_default();
    let length = after.iter().take(most).position(|&b| !body(b)).unwrap_or(after.len().min(most));
    // `body` accepts ASCII only, so this cuts between characters.
    text.get(from..from + length).unwrap_or_default()
}

fn ahead(text: &str, from: usize, body: fn(u8) -> bool) -> &str {
    upto(text, from, body, AHEAD)
}

/// Those that lead up to `to`.
fn behind(text: &str, to: usize, body: fn(u8) -> bool) -> &str {
    let before = &text.as_bytes()[..to];
    let length = before.iter().rev().take(BEHIND).position(|&b| !body(b)).unwrap_or(before.len().min(BEHIND));
    text.get(to - length..to).unwrap_or_default()
}

/// The value that follows a name, as in `name = "value"`, and where it starts.
fn after_name(text: &str, from: usize, body: fn(u8) -> bool) -> (usize, &str) {
    let gap = |b: u8| matches!(b, b' ' | b'\t' | b'=' | b':' | b'"' | b'\'' | b'>');
    let start = from + ahead(text, from, gap).len();
    (start, ahead(text, start, body))
}

/// The line around `at`, or as much of it as is near.
fn line(text: &str, at: usize) -> &str {
    let near = |b: u8| b != b'\n' && b.is_ascii();
    let from = at - behind(text, at, near).len();
    text.get(from..at + ahead(text, at, near).len().min(512)).unwrap_or_default()
}

fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}
fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}
fn is_alphanumeric(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}
/// Letters, digits, `_` and `-`.
fn is_url_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}
fn is_base64(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'='
}

/// Letters and digits, not one of them alone.
fn mixed(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().any(|b| b.is_ascii_alphabetic())
}
/// Digits, capitals and small letters, which names in code rarely hold all at once.
fn random(s: &str) -> bool {
    mixed(s) && s.bytes().any(|b| b.is_ascii_uppercase()) && s.bytes().any(|b| b.is_ascii_lowercase())
}
/// At least `least` of them, letters and digits.
fn long(s: &str, least: usize) -> bool {
    s.len() >= least && mixed(s)
}
/// Whether the parts between `at` have these lengths.
fn parts(s: &str, at: char, lengths: &[usize]) -> bool {
    s.split(at).map(str::len).eq(lengths.iter().copied())
}

/// Stops a commit, if it is one.
fn sure(is: bool) -> Option<bool> {
    is.then_some(true)
}
/// Only warns, if it is one.
fn warn(is: bool) -> Option<bool> {
    is.then_some(false)
}

/// CRC-32 as in zip files.
fn crc32(data: impl IntoIterator<Item = u8>) -> u32 {
    !data
        .into_iter()
        .fold(u32::MAX, |crc, byte| (0..8).fold(crc ^ u32::from(byte), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}

/// A number written with `digits`, filled up with the first one to `width`.
fn written(mut number: u32, digits: &[u8], width: usize) -> String {
    let base = digits.len() as u32;
    let mut out = vec![digits[0]; width];
    for slot in out.iter_mut().rev() {
        *slot = digits[(number % base) as usize];
        number /= base;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A filled-in example rather than a secret.
pub(crate) fn is_filler(random: &str) -> bool {
    let mut seen = [false; 256];
    random.bytes().for_each(|b| seen[b as usize] = true);
    seen.iter().filter(|s| **s).count() < 6 || ["EXAMPLE", "XXXXXX", "xxxxxx"].iter().any(|f| random.contains(f))
}

#[cfg(test)]
mod tests;

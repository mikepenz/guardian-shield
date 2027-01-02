//! OSV records, reduced to what decisions need.

use guardian_registry::{ALL, Ecosystem};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{
    borrow::{Borrow, Cow},
    collections::{BTreeMap, btree_map},
    fmt,
    fs::File,
    io::{self, BufRead, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    path::Path,
    sync::{Arc, mpsc},
    thread,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advisory {
    #[serde(skip)]
    pub id: String,
    #[serde(rename = "m", default, skip_serializing_if = "std::ops::Not::not")]
    pub malware: bool,
    #[serde(rename = "s", default)]
    pub severity: Severity,
    /// `introduced` (empty for "from the start") and where it ends.
    #[serde(rename = "r", default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<(String, End)>,
    #[serde(rename = "v", default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<String>,
    /// One line about the problem. Malware has none, since it always says the same.
    #[serde(rename = "t", default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// CVE numbers.
    #[serde(rename = "c", default, skip_serializing_if = "Vec::is_empty")]
    pub cves: Vec<String>,
    /// Other names of the same problem that are not CVE numbers, such as the ID of the record another database keeps.
    #[serde(rename = "a", default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// The day it was published, such as `2026-12-31`. Empty if it does not say.
    #[serde(rename = "p", default, skip_serializing_if = "String::is_empty")]
    pub published: String,
}

/// Goes up when more of a record is kept. Then everything is loaded once more.
pub const FORM: &str = "5";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum End {
    #[serde(rename = "f")]
    Fixed(String),
    #[serde(rename = "l")]
    Last(String),
    #[serde(rename = "o")]
    Open,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    #[default]
    Unknown,
    Low,
    Medium,
    High,
    Critical,
}

impl Advisory {
    pub fn affects(&self, eco: &dyn Ecosystem, version: &str) -> bool {
        eco.is_version(version) && self.covers(eco, version)
    }

    /// As [`Self::affects`], for a version that is known to be one.
    pub fn covers(&self, eco: &dyn Ecosystem, version: &str) -> bool {
        self.versions.iter().any(|v| v == version || eco.compare(v, version).is_eq())
            || self.ranges.iter().any(|(from, end)| {
                (from.is_empty() || eco.compare(version, from).is_ge())
                    && match end {
                        End::Fixed(v) => eco.compare(version, v).is_lt(),
                        End::Last(v) => eco.compare(version, v).is_le(),
                        End::Open => true,
                    }
            })
    }

    /// The first version without the problem, for someone who uses `version`.
    pub fn fixed_in(&self, eco: &dyn Ecosystem, version: &str) -> Option<&str> {
        let ends = self.ranges.iter().filter_map(|(_, e)| if let End::Fixed(v) = e { Some(v.as_str()) } else { None });
        ends.filter(|v| eco.compare(v, version).is_gt()).min_by(|a, b| eco.compare(a, b))
    }

    /// Everything the record goes by.
    fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.id).chain(&self.aliases).chain(&self.cves).map(String::as_str)
    }
}

/// The lowest version known to be free of all these records, for someone who uses `version`.
pub fn update_to<'a, A: Borrow<Advisory>>(eco: &dyn Ecosystem, all: &'a [A], version: &'a str) -> Option<String> {
    let mut to = version;
    // Each step leaves some ranges behind and can run into others.
    for _ in 0..=all.iter().map(|a| a.borrow().ranges.len() + 1).sum() {
        let mut bad = all.iter().map(Borrow::borrow).filter(|a| a.affects(eco, to)).peekable();
        if bad.peek().is_none() {
            return (to != version).then(|| to.to_owned());
        }
        // The furthest of the fixes. A record that names none can still be left behind by it, as one that lists single
        // versions can be by the fix that another record of the same problem names.
        to = bad.filter_map(|a| a.fixed_in(eco, to)).max_by(|a, b| eco.compare(a, b))?;
    }
    None
}

/// Records of one package that are about the same problem: they share an ID, an alias or a CVE number, also by way of
/// another record.
pub struct Problem<'a> {
    /// All of them, whether they are about the version that was asked for or not.
    records: Vec<&'a Advisory>,
    /// Those that are, the one to name the problem by first. Never empty.
    hits: Vec<&'a Advisory>,
}

impl<'a> Problem<'a> {
    pub fn id(&self) -> &'a str {
        &self.hits[0].id
    }
    pub fn malware(&self) -> bool {
        self.hits.iter().any(|a| a.malware)
    }
    /// The highest that one of the records gives it.
    pub fn severity(&self) -> Severity {
        self.hits.iter().map(|a| a.severity).max().unwrap_or_default()
    }
    pub fn summary(&self) -> &'a str {
        self.hits.iter().map(|a| a.summary.as_str()).find(|s| !s.is_empty()).unwrap_or_default()
    }
    pub fn cves(&self) -> Vec<&'a str> {
        unique(self.hits.iter().flat_map(|a| a.cves.iter().map(String::as_str)))
    }
    /// The IDs of all records.
    pub fn ids(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.records.iter().map(|a| a.id.as_str())
    }
    /// Everything the problem goes by: the IDs of its records, their aliases and CVE numbers.
    pub fn names(&self) -> Vec<&'a str> {
        unique(self.records.iter().flat_map(|a| a.names()))
    }
    pub fn is(&self, name: &str) -> bool {
        self.records.iter().any(|a| a.names().any(|n| n == name))
    }
    /// The day the first of its records was published, so that a later copy elsewhere does not make it new. Empty if
    /// none says.
    pub fn published(&self) -> &'a str {
        self.records.iter().map(|a| a.published.as_str()).filter(|p| !p.is_empty()).min().unwrap_or_default()
    }
    pub fn affects(&self, eco: &dyn Ecosystem, version: &str) -> bool {
        self.records.iter().any(|a| a.affects(eco, version))
    }
    /// The lowest version known to be free of it, which every record has to agree with.
    pub fn fixed_in<'v>(&'v self, eco: &dyn Ecosystem, version: &'v str) -> Option<String> {
        update_to(eco, &self.records, version)
    }
}

fn unique<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut all: Vec<&str> = Vec::new();
    for name in names {
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The problems that `version` of one package has, from all records of that package. Without a version, all of them.
pub fn problems<'a>(eco: &dyn Ecosystem, all: &'a [Advisory], version: &str) -> Vec<Problem<'a>> {
    let is = |a: &Advisory| version.is_empty() || a.affects(eco, version);
    // Most packages with a report have just one, and nothing needs to be put together for those.
    if let [one] = all {
        return if is(one) { vec![Problem { records: vec![one], hits: vec![one] }] } else { Vec::new() };
    }
    let hit: Vec<bool> = all.iter().map(is).collect();
    if !hit.contains(&true) {
        return Vec::new();
    }
    let mut of: Vec<usize> = (0..all.len()).collect();
    // Records with a name in common lie next to each other once sorted by name. This costs less than a map of names.
    let mut names: Vec<(&str, usize)> = Vec::with_capacity(all.len() * 3);
    names.extend(all.iter().enumerate().flat_map(|(i, a)| a.names().map(move |n| (n, i))));
    names.sort_unstable();
    for pair in names.windows(2) {
        if pair[0].0 == pair[1].0 {
            let (x, y) = (root(&mut of, pair[0].1), root(&mut of, pair[1].1));
            of[x.max(y)] = x.min(y);
        }
    }
    // A group stands under its first record, so the order stays the one of the records.
    let mut groups: Vec<Problem> = Vec::new();
    let mut at = vec![0; all.len()];
    for (i, a) in all.iter().enumerate() {
        let first = root(&mut of, i);
        if first == i {
            at[i] = groups.len();
            groups.push(Problem { records: Vec::new(), hits: Vec::new() });
        }
        let group = &mut groups[at[first]];
        group.records.push(a);
        if hit[i] {
            group.hits.push(a);
        }
    }
    groups.retain(|g| !g.hits.is_empty());
    for g in &mut groups {
        // Named after the malware report, else after the advisory of GitHub, which is the one most tools know.
        g.hits.sort_by_key(|a| (!a.malware, !a.id.starts_with("MAL-"), !a.id.starts_with("GHSA-"), a.id.as_str()));
    }
    groups
}

fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// One advisory for one package. `advisory` is `None` when the record was withdrawn.
pub struct Entry {
    pub eco: &'static dyn Ecosystem,
    pub package: String,
    pub advisory: Advisory,
}

/// The parts of an OSV record we read. Everything else is skipped without being stored.
#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow, default)]
    summary: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    details: Option<Cow<'a, str>>,
    #[serde(default)]
    aliases: Vec<String>,
    /// The reports that a record of a distribution, such as Homebrew, is about.
    #[serde(default)]
    upstream: Vec<String>,
    #[serde(borrow, default)]
    severity: Vec<Score<'a>>,
    #[serde(borrow)]
    withdrawn: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    published: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    affected: Vec<Affected<'a>>,
    #[serde(default)]
    database_specific: Option<Specific>,
}
#[derive(Deserialize)]
struct Score<'a> {
    #[serde(borrow)]
    score: Cow<'a, str>,
}
#[derive(Deserialize)]
struct Affected<'a> {
    #[serde(borrow)]
    package: Option<Package<'a>>,
    #[serde(default)]
    ranges: Vec<Range>,
    #[serde(default)]
    versions: Vec<String>,
}
#[derive(Deserialize)]
struct Package<'a> {
    #[serde(borrow)]
    ecosystem: Cow<'a, str>,
    #[serde(borrow)]
    name: Cow<'a, str>,
}
#[derive(Deserialize)]
struct Range {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    events: Vec<Event>,
}
#[derive(Deserialize)]
struct Event {
    introduced: Option<String>,
    fixed: Option<String>,
    last_affected: Option<String>,
}
#[derive(Deserialize)]
struct Specific {
    severity: Option<serde_json::Value>,
    #[serde(default)]
    cwe_ids: Option<Vec<String>>,
}

pub struct Parsed {
    pub id: String,
    /// Empty for a withdrawn record.
    pub entries: Vec<Entry>,
    /// The day and the description of a report that is new. Older ones have too much text to keep all of it.
    pub text: Option<(String, String)>,
}

/// The longest description that is kept of one report.
const LONGEST: usize = 2000;
/// A day that nothing is new after.
const NEVER: &str = "9999";

pub fn parse(json: &[u8]) -> Result<Parsed, serde_json::Error> {
    parse_since(json, NEVER)
}

/// As [`parse`], keeping the description of a report that was published on the day `since` or later.
pub fn parse_since(json: &[u8], since: &str) -> Result<Parsed, serde_json::Error> {
    let record: Record = serde_json::from_slice(json)?;
    let id = record.id.into_owned();
    if record.withdrawn.is_some() {
        return Ok(Parsed { id, entries: Vec::new(), text: None });
    }
    let specific = record.database_specific;
    let severity = match specific.as_ref().and_then(|s| s.severity.as_ref()?.as_str()) {
        Some("CRITICAL") => Severity::Critical,
        Some("HIGH") => Severity::High,
        Some("MODERATE" | "MEDIUM") => Severity::Medium,
        Some("LOW") => Severity::Low,
        // The worst, when the versions of the standard disagree.
        _ => record.severity.iter().map(|s| rated(&s.score)).max().unwrap_or_default(),
    };
    // CWE-506 is "embedded malicious code".
    let malware = id.starts_with("MAL-") || specific.and_then(|s| s.cwe_ids).is_some_and(|c| c.iter().any(|c| c == "CWE-506"));
    let published = record.published.as_deref().and_then(day).unwrap_or_default().to_owned();
    // Malware always says the same.
    let text = (!malware && !published.is_empty() && published.as_str() >= since)
        .then(|| record.details.as_deref().map(description))
        .flatten()
        .filter(|t| !t.is_empty())
        .map(|t| (published.clone(), t));
    let line = |t: Option<Cow<str>>| {
        t.and_then(|t| {
            t.lines().map(|l| l.trim_matches(['#', ' '])).find(|l| !l.is_empty()).map(|l| l.chars().take(200).collect::<String>())
        })
    };
    let summary = if malware { String::new() } else { line(record.summary).or_else(|| line(record.details)).unwrap_or_default() };
    let (mut cves, aliases): (Vec<String>, Vec<String>) = record.aliases.into_iter().partition(|a| a.starts_with("CVE-"));
    cves.extend(record.upstream.into_iter().filter(|a| a.starts_with("CVE-")));
    let mut entries: Vec<Entry> = Vec::new();
    for a in record.affected {
        let Some(package) = a.package else { continue };
        let Some(eco) = ALL.iter().copied().find(|e| !e.osv().is_empty() && e.osv() == package.ecosystem) else { continue };
        let name = eco.normalize(&package.name);
        let spelled = |v: String| if v.is_empty() { v } else { eco.advisory_version(v) };
        let ranges = a.ranges.into_iter().filter(|r| r.kind != "GIT").flat_map(|r| ranges(r.events));
        let ranges = ranges.map(|(from, end)| {
            let end = match end {
                End::Fixed(v) => End::Fixed(spelled(v)),
                End::Last(v) => End::Last(spelled(v)),
                End::Open => End::Open,
            };
            (spelled(from), end)
        });
        let ranges = ranges.collect::<Vec<_>>();
        // The version list repeats what the ranges say, so keep it only when there are none.
        let versions = if ranges.is_empty() { a.versions } else { Vec::new() };
        match entries.iter_mut().find(|e| e.eco.id() == eco.id() && e.package == name) {
            Some(e) => {
                e.advisory.ranges.extend(ranges);
                e.advisory.versions.extend(versions);
            }
            None => entries.push(Entry {
                eco,
                package: name,
                advisory: Advisory {
                    id: id.clone(),
                    malware,
                    severity,
                    ranges,
                    versions,
                    summary: summary.clone(),
                    cves: cves.clone(),
                    aliases: aliases.clone(),
                    published: published.clone(),
                },
            }),
        }
    }
    // A report about nothing we cover has no place to show its text.
    let text = text.filter(|_| !entries.is_empty());
    Ok(Parsed { id, entries, text })
}

/// The day of a time such as `2026-12-31T06:23:17Z`.
fn day(time: &str) -> Option<&str> {
    let day = time.get(..10)?;
    day.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }).then_some(day)
}

fn description(details: &str) -> String {
    let kept = details.trim().chars().filter(|&c| c == '\n' || !c.is_control()).take(LONGEST + 1);
    let mut text: String = kept.collect();
    if let Some((cut, _)) = text.char_indices().nth(LONGEST) {
        text.truncate(cut);
        text.push('…');
    }
    text
}

/// The severity that the CVSS standard gives to a rating such as `CVSS:3.1/AV:N/…`.
fn rated(vector: &str) -> Severity {
    match vector.parse::<cvss::Cvss>().map(|c| c.severity()) {
        Ok(cvss::Severity::Critical) => Severity::Critical,
        Ok(cvss::Severity::High) => Severity::High,
        Ok(cvss::Severity::Medium) => Severity::Medium,
        Ok(cvss::Severity::Low | cvss::Severity::None) => Severity::Low,
        Err(_) => Severity::Unknown,
    }
}

fn ranges(events: Vec<Event>) -> Vec<(String, End)> {
    let (mut out, mut from) = (Vec::new(), None);
    for e in events {
        if let Some(v) = e.introduced {
            if let Some(open) = from.replace(if v == "0" { String::new() } else { v }) {
                out.push((open, End::Open));
            }
        } else if let Some(end) = e.fixed.map(End::Fixed).or(e.last_affected.map(End::Last)) {
            out.push((from.take().unwrap_or_default(), end));
        }
    }
    out.extend(from.map(|f| (f, End::Open)));
    out
}

/// The records that one list of an ecosystem stands for, by package. `None` for a file that cannot be read as that list,
/// and for one that names nothing: an empty answer must not look as if everything was fine now.
pub fn warned(eco: &dyn Ecosystem, list: &guardian_registry::List, body: &[u8]) -> Option<Vec<(String, Advisory)>> {
    // A list may name a package more than once. Malware counts over a warning, and neither widens the other.
    let mut by_package = BTreeMap::new();
    for w in (list.read)(body)? {
        match by_package.entry(eco.normalize(&w.package)) {
            btree_map::Entry::Vacant(e) => drop(e.insert(w)),
            btree_map::Entry::Occupied(mut e) => {
                let known = e.get_mut();
                if w.malware && !known.malware {
                    *known = w;
                } else if w.malware == known.malware {
                    // No versions at all means all of them.
                    if known.versions.is_empty() || w.versions.is_empty() {
                        known.versions.clear();
                    } else {
                        known.versions.extend(w.versions);
                    }
                }
            }
        }
    }
    let records = by_package.into_iter().map(|(package, mut w)| {
        w.versions.sort_unstable();
        w.versions.dedup();
        let ranges = if w.versions.is_empty() { vec![(String::new(), End::Open)] } else { Vec::new() };
        let advisory = Advisory {
            id: format!("{}{package}", list.prefix),
            malware: w.malware,
            severity: Severity::Unknown,
            ranges,
            versions: w.versions,
            summary: w.why,
            cves: Vec::new(),
            aliases: Vec::new(),
            published: String::new(),
        };
        (package, advisory)
    });
    Some(records.collect::<Vec<_>>()).filter(|r| !r.is_empty())
}

/// One open file, with a position and a buffer per copy.
#[derive(Clone)]
struct Shared {
    file: Arc<File>,
    at: u64,
    buffer: Vec<u8>,
    /// Where the buffer starts in the file.
    start: u64,
}
impl Read for Shared {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let end = self.start + self.buffer.len() as u64;
        if !(self.start..end).contains(&self.at) {
            self.buffer.resize(1 << 16, 0);
            let n = self.file.read_at(&mut self.buffer, self.at)?;
            self.buffer.truncate(n);
            self.start = self.at;
        }
        let n = (&self.buffer[(self.at - self.start) as usize..]).read(out)?;
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Shared {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
            SeekFrom::End(n) => self.file.metadata()?.len().checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// Reads an OSV archive with several threads. Returns the number of records that could not be read.
pub fn read_archive(path: &Path, since: &str, mut each: impl FnMut(Parsed)) -> io::Result<usize> {
    let archive =
        zip::ZipArchive::new(Shared { file: File::open(path)?.into(), at: 0, buffer: Vec::new(), start: 0 }).map_err(io::Error::other)?;
    let count = archive.len();
    let threads = thread::available_parallelism().map_or(2, |n| n.get().min(6));
    let (tx, rx) = mpsc::sync_channel::<Vec<Parsed>>(threads * 2);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|t| {
                // Copies share the index, which is large with hundreds of thousands of records.
                let (tx, mut zip) = (tx.clone(), archive.clone());
                scope.spawn(move || -> io::Result<usize> {
                    let (mut json, mut batch, mut bad) = (Vec::new(), Vec::with_capacity(256), 0);
                    for i in (count * t / threads)..(count * (t + 1) / threads) {
                        json.clear();
                        // A record is a few KB; the limit only guards against a broken archive.
                        zip.by_index(i).map_err(io::Error::other)?.take(64 << 20).read_to_end(&mut json)?;
                        match parse_since(&json, since) {
                            Ok(p) => batch.push(p),
                            Err(_) => bad += 1,
                        }
                        if batch.len() == 256 && tx.send(std::mem::replace(&mut batch, Vec::with_capacity(256))).is_err() {
                            break;
                        }
                    }
                    let _ = tx.send(batch);
                    Ok(bad)
                })
            })
            .collect();
        drop(tx);
        rx.iter().flatten().for_each(&mut each);
        workers.into_iter().map(|w| w.join().unwrap_or_else(|_| Err(io::Error::other("reader stopped")))).sum()
    })
}

/// Reads one file with all records, `{"advisories": {"package": [record, …], …}}`, one record at a time. Returns the
/// number of records that could not be read.
pub fn read_list(path: &Path, since: &str, each: impl FnMut(Parsed)) -> io::Result<usize> {
    let mut file = io::BufReader::with_capacity(1 << 18, File::open(path)?);
    let packed = file.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let text: Box<dyn Read> = if packed { Box::new(flate2::bufread::GzDecoder::new(file)) } else { Box::new(file) };
    let mut list = List { each, since, bad: 0, read: 0 };
    let mut json = serde_json::Deserializer::from_reader(io::BufReader::with_capacity(1 << 18, text));
    list.deserialize(&mut json)?;
    json.end()?;
    // An empty answer must not look as if everything was fine now.
    if list.read == 0 { Err(io::Error::other("the list has no records")) } else { Ok(list.bad) }
}

struct List<'s, F> {
    each: F,
    since: &'s str,
    bad: usize,
    read: usize,
}

impl<'de, F: FnMut(Parsed)> DeserializeSeed<'de> for &mut List<'_, F> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

/// Goes down through objects to the lists in them. Everything but the lists of records is skipped.
impl<'de, F: FnMut(Parsed)> Visitor<'de> for &mut List<'_, F> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("lists of records")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if key == "meta" {
                map.next_value::<IgnoredAny>()?;
            } else {
                map.next_value_seed(&mut *self)?;
            }
        }
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(record) = seq.next_element::<Box<RawValue>>()? {
            match parse_since(record.get().as_bytes(), self.since) {
                Ok(p) => {
                    self.read += 1;
                    (self.each)(p);
                }
                Err(_) => self.bad += 1,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::by_id;

    #[test]
    fn an_update_must_clear_every_problem() {
        let eco = guardian_registry::by_id("npm").unwrap();
        let bad = |from: &str, end: End| Advisory {
            id: String::new(),
            malware: false,
            severity: Severity::Low,
            ranges: vec![(from.into(), end)],
            versions: vec![],
            summary: String::new(),
            cves: vec![],
            aliases: vec![],
            published: String::new(),
        };
        let a = bad("", End::Fixed("1.2.0".into()));
        let b = bad("1.1.0", End::Fixed("1.4.0".into()));
        assert_eq!(update_to(eco, &[a.clone(), b.clone()], "1.0.0").as_deref(), Some("1.4.0"));
        assert_eq!(update_to(eco, &[a.clone(), bad("1.2.0", End::Open)], "1.0.0"), None);
        assert_eq!(update_to(eco, &[a, b], "1.4.0"), None, "nothing to do");
    }

    #[test]
    fn records_of_the_same_problem_are_one() {
        let npm = by_id("npm").unwrap();
        let record = |id: &str, severity, names: [&[&str]; 2], end: End| Advisory {
            id: id.into(),
            malware: id.starts_with("MAL-"),
            severity,
            ranges: vec![("".into(), end)],
            versions: vec![],
            summary: String::new(),
            cves: names[0].iter().map(|&n| n.into()).collect(),
            aliases: names[1].iter().map(|&n| n.into()).collect(),
            published: String::new(),
        };
        let fixed = |v: &str| End::Fixed(v.into());
        // Two share a CVE number, and a third one only names one of those two. The fourth has nothing to do with them.
        let all = [
            record("GHSA-1", Severity::Medium, [&["CVE-1"], &[]], fixed("1.2.0")),
            record("GHSA-2", Severity::Low, [&[], &[]], fixed("3.0.0")),
            record("PYSEC-1", Severity::Critical, [&["CVE-1"], &[]], fixed("1.3.0")),
            record("X-1", Severity::Unknown, [&[], &["PYSEC-1"]], fixed("1.1.0")),
        ];
        let found = problems(npm, &all, "1.0.0");
        let ids = |p: &Problem| p.ids().collect::<Vec<_>>().join(" ");
        assert_eq!(found.iter().map(ids).collect::<Vec<_>>(), ["GHSA-1 PYSEC-1 X-1", "GHSA-2"]);
        let one = &found[0];
        assert_eq!((one.id(), one.severity(), one.malware()), ("GHSA-1", Severity::Critical, false));
        assert_eq!(one.fixed_in(npm, "1.0.0").as_deref(), Some("1.3.0"), "no record has it any more");
        assert_eq!(one.names(), ["GHSA-1", "CVE-1", "PYSEC-1", "X-1"]);
        assert!(one.is("X-1") && one.is("CVE-1") && !one.is("GHSA-2"));
        // Only the records that are about the version say how bad it is and give it its name.
        let later = problems(npm, &all, "1.2.5");
        assert_eq!((later[0].id(), later[0].severity(), later.len()), ("PYSEC-1", Severity::Critical, 2));
        assert_eq!(problems(npm, &all, "1.3.0").iter().map(ids).collect::<Vec<_>>(), ["GHSA-2"]);
        assert!(problems(npm, &all, "3.0.0").is_empty() && problems(npm, &[], "").is_empty());
        assert_eq!(problems(npm, &all, "").len(), 2);

        // A malware report names it, and a record that only lists versions does not hide the fix of another one.
        let mut listed = record("PYSEC-2", Severity::Unknown, [&["CVE-2"], &[]], End::Open);
        (listed.ranges, listed.versions) = (vec![], vec!["1.0.0".into()]);
        let all = [record("GHSA-3", Severity::High, [&["CVE-2"], &[]], fixed("1.5.0")), listed];
        assert_eq!(problems(npm, &all, "1.0.0")[0].fixed_in(npm, "1.0.0").as_deref(), Some("1.5.0"));
        let all = [all[0].clone(), record("MAL-1", Severity::Unknown, [&[], &["GHSA-3"]], End::Open)];
        let one = &problems(npm, &all, "1.0.0")[0];
        assert_eq!((one.id(), one.severity(), one.malware(), one.fixed_in(npm, "1.0.0")), ("MAL-1", Severity::High, true, None));
    }

    #[test]
    fn ranges_and_fixes() {
        let p = parse(br#"{"id":"GHSA-1","details":"x","affected":[{"package":{"ecosystem":"npm","name":"a"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.2.3"},{"introduced":"2.0.0"},{"last_affected":"2.1.0"}]}],"versions":["9.9.9"]},{"package":{"ecosystem":"Linux","name":"b"}}],"database_specific":{"severity":"HIGH","cwe_ids":["CWE-79"]}}"#).unwrap();
        assert_eq!(p.entries.len(), 1);
        let names = parse(br#"{"id":"PYSEC-1","aliases":["CVE-2026-1","GHSA-9"],"upstream":["CVE-2026-2","DLA-1"],"affected":[{"package":{"ecosystem":"PyPI","name":"a"}}]}"#).unwrap();
        let names = &names.entries[0].advisory;
        assert_eq!((names.cves.join(" "), names.aliases.join(" ")), ("CVE-2026-1 CVE-2026-2".into(), "GHSA-9".into()));
        let (a, npm) = (&p.entries[0].advisory, by_id("npm").unwrap());
        assert!(!a.malware && a.severity == Severity::High);
        for (v, hit) in [("1.2.2", true), ("1.2.3", false), ("2.0.0", true), ("2.1.0", true), ("2.1.1", false), ("0.0.1", true)] {
            assert_eq!(a.affects(npm, v), hit, "{v}");
        }
        assert_eq!(a.fixed_in(npm, "1.0.0"), Some("1.2.3"));
        assert_eq!(a.fixed_in(npm, "2.0.0"), None);
        let json = serde_json::to_string(a).unwrap();
        assert_eq!(Advisory { id: "GHSA-1".into(), ..serde_json::from_str(&json).unwrap() }, *a);
    }

    #[test]
    fn go_versions_get_the_v_that_go_writes() {
        let p = parse(br#"{"id":"GO-1","affected":[{"package":{"ecosystem":"Go","name":"github.com/A/b"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.2.3"},{"introduced":"2.0.0"},{"last_affected":"2.1.0"}]}]}]}"#).unwrap();
        let (entry, go) = (&p.entries[0], by_id("go").unwrap());
        assert_eq!(entry.package, "github.com/A/b", "case counts");
        assert!(entry.advisory.affects(go, "v1.0.0") && entry.advisory.affects(go, "v2.1.0") && !entry.advisory.affects(go, "v1.2.3"));
        assert_eq!(entry.advisory.fixed_in(go, "v1.0.0"), Some("v1.2.3"));
        assert_eq!(update_to(go, std::slice::from_ref(&entry.advisory), "v1.0.0").as_deref(), Some("v1.2.3"));
    }

    #[test]
    fn swift_packages_are_matched_by_their_address_and_only_as_releases() {
        let p = parse(br#"{"id":"GHSA-2","affected":[{"package":{"ecosystem":"SwiftURL","name":"github.com/emqx/CocoaMQTT"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"2.0.0"}]}]}]}"#).unwrap();
        let (entry, swift) = (&p.entries[0], by_id("swift").unwrap());
        assert_eq!((entry.eco.id(), entry.package.as_str()), ("swift", "github.com/emqx/cocoamqtt"));
        assert!(entry.advisory.affects(swift, "1.9.9") && !entry.advisory.affects(swift, "2.0.0"));
        for no_release in ["branch main @ f455c29", "commit f455c29", ""] {
            assert!(!entry.advisory.affects(swift, no_release), "{no_release}");
        }
    }

    #[test]
    fn a_list_in_one_file() {
        let record = |id: &str, score: &str| {
            format!(
                r#"{{"id":"{id}","upstream":["CVE-1"],"affected":[{{"package":{{"ecosystem":"Homebrew","name":"jq"}},"ranges":[{{"type":"ECOSYSTEM","events":[{{"introduced":"0"}},{{"fixed":"1.8_1"}}]}}]}}],"severity":[{{"type":"CVSS_V3","score":"{score}"}}]}}"#
            )
        };
        let list = format!(
            r#"{{"meta":{{"count":[1]}},"advisories":{{"jq":[{},{{"id":3}},{}]}}}}"#,
            record("A", "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"),
            record("B", "CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:N/VI:N/VA:H/SC:N/SI:N/SA:N")
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list");
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        io::Write::write_all(&mut packed, list.as_bytes()).unwrap();
        let packed = packed.finish().unwrap();
        for body in [list.as_bytes(), &packed] {
            std::fs::write(&path, body).unwrap();
            let mut all = Vec::new();
            assert_eq!(read_list(&path, NEVER, |p| all.extend(p.entries)).unwrap(), 1, "one record is broken");
            let (a, eco) = (&all[0].advisory, by_id("homebrew").unwrap());
            assert_eq!(
                (all.len(), a.severity, all[1].advisory.severity, a.cves.as_slice()),
                (2, Severity::Critical, Severity::High, &["CVE-1".to_owned()][..])
            );
            assert!(a.affects(eco, "1.8") && !a.affects(eco, "1.8_1"));
            // A part of the file, or none, is not a list with fewer problems.
            for part in [&body[..body.len() / 2], b"", b"{}"] {
                std::fs::write(&path, part).unwrap();
                assert!(read_list(&path, NEVER, |_| ()).is_err());
            }
        }
    }

    #[test]
    fn the_extension_galleries_are_ecosystems_of_their_own() {
        let p = parse(br#"{"id":"MAL-2","affected":[{"package":{"ecosystem":"VSCode","name":"Nrwl.Angular-Console"},"versions":["18.95.0"]},{"package":{"ecosystem":"VSCode:https://open-vsx.org","name":"nrwl.angular-console"},"versions":["18.95.0"]},{"package":{"ecosystem":"VSCode:https://elsewhere.test","name":"a.b"}}]}"#).unwrap();
        let found: Vec<_> = p.entries.iter().map(|e| (e.eco.id(), e.package.as_str())).collect();
        assert_eq!(found, [("vscode", "nrwl.angular-console"), ("openvsx", "nrwl.angular-console")]);
        let (a, eco) = (&p.entries[0].advisory, by_id("vscode").unwrap());
        assert!(a.malware && a.affects(eco, "18.95.0") && !a.affects(eco, "18.96.0"), "only the release that was taken over");
    }

    #[test]
    fn a_package_named_twice_is_one_record() {
        fn read(_: &[u8]) -> Option<Vec<guardian_registry::Warning>> {
            let warning = |package: &str, versions: &[&str], malware, why: &str| guardian_registry::Warning {
                package: package.into(),
                versions: versions.iter().map(|v| (*v).to_owned()).collect(),
                malware,
                why: why.into(),
            };
            Some(vec![
                warning("a.more", &["2"], false, "first"),
                warning("A.More", &["1", "2"], false, "second"),
                warning("a.worse", &[], false, "spam"),
                warning("a.worse", &["1"], true, "malware"),
                warning("a.worse", &[], false, "spam"),
                warning("a.all", &["1"], false, "one"),
                warning("a.all", &[], false, "all"),
            ])
        }
        let list = guardian_registry::List { key: "t", prefix: "TEST-", url: "", page: "", largest: 100, read };
        let records = warned(by_id("vscode").unwrap(), &list, b"").unwrap();
        let records: Vec<_> = records.iter().map(|(p, a)| (p.as_str(), a.versions.join(","), a.malware, a.summary.as_str())).collect();
        assert_eq!(
            records,
            [("a.all", String::new(), false, "one"), ("a.more", "1,2".into(), false, "first"), ("a.worse", "1".into(), true, "malware")]
        );
    }

    #[test]
    fn a_list_says_all_versions_or_some() {
        fn read(_: &[u8]) -> Option<Vec<guardian_registry::Warning>> {
            let warning = |package: &str, versions: &[&str], malware| guardian_registry::Warning {
                package: package.into(),
                versions: versions.iter().map(|v| (*v).to_owned()).collect(),
                malware,
                why: "Listed".into(),
            };
            Some(vec![warning("A.All", &[], true), warning("a.some", &["1.0.0"], false)])
        }
        let list = guardian_registry::List { key: "t", prefix: "TEST-", url: "", page: "", largest: 100, read };
        let eco = by_id("vscode").unwrap();
        let all = warned(eco, &list, b"").unwrap();
        let (all, some) = (&all[0], &all[1]);
        assert_eq!((all.0.as_str(), all.1.id.as_str()), ("a.all", "TEST-a.all"));
        assert!(all.1.malware && all.1.affects(eco, "0.0.1") && all.1.affects(eco, "99.0.0"));
        assert!(!some.1.malware && some.1.affects(eco, "1.0.0") && !some.1.affects(eco, "1.0.1"));
        let empty = guardian_registry::List { read: |_| Some(Vec::new()), ..list };
        assert!(warned(eco, &empty, b"").is_none(), "nothing is not all clear");
    }

    #[test]
    fn malware_and_withdrawn() {
        let p = parse(br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"PyPI","name":"My_Pkg"},"versions":["1.0"]}]}"#).unwrap();
        assert!(p.entries[0].advisory.malware && p.entries[0].package == "my-pkg");
        assert!(p.entries[0].advisory.affects(by_id("pypi").unwrap(), "1.0.0"));
        assert!(parse(br#"{"id":"MAL-1","withdrawn":"2024-01-01T00:00:00Z","affected":[]}"#).unwrap().entries.is_empty());
    }
}

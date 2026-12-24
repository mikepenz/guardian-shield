//! OSV records, reduced to what decisions need.

use guardian_registry::{ALL, Ecosystem};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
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
}

/// Goes up when more of a record is kept. Then everything is loaded once more.
pub const FORM: &str = "2";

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
}

/// The lowest version known to be free of all these problems, for someone who uses `version`.
pub fn update_to(eco: &dyn Ecosystem, all: &[Advisory], version: &str) -> Option<String> {
    let mut to = version.to_owned();
    // Each step clears one problem and can run into another one.
    for _ in 0..=all.len() {
        let Some(bad) = all.iter().find(|a| a.affects(eco, &to)) else { return Some(to).filter(|t| t != version) };
        to = bad.fixed_in(eco, &to)?.to_owned();
    }
    None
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
    #[serde(borrow)]
    withdrawn: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    affected: Vec<Affected<'a>>,
    #[serde(default)]
    database_specific: Option<Specific>,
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
}

pub fn parse(json: &[u8]) -> Result<Parsed, serde_json::Error> {
    let record: Record = serde_json::from_slice(json)?;
    let id = record.id.into_owned();
    if record.withdrawn.is_some() {
        return Ok(Parsed { id, entries: Vec::new() });
    }
    let specific = record.database_specific;
    let severity = match specific.as_ref().and_then(|s| s.severity.as_ref()?.as_str()) {
        Some("CRITICAL") => Severity::Critical,
        Some("HIGH") => Severity::High,
        Some("MODERATE" | "MEDIUM") => Severity::Medium,
        Some("LOW") => Severity::Low,
        _ => Severity::Unknown,
    };
    // CWE-506 is "embedded malicious code".
    let malware = id.starts_with("MAL-") || specific.and_then(|s| s.cwe_ids).is_some_and(|c| c.iter().any(|c| c == "CWE-506"));
    let line = |t: Option<Cow<str>>| t.and_then(|t| t.lines().map(|l| l.trim_matches(['#', ' '])).find(|l| !l.is_empty()).map(|l| l.chars().take(200).collect::<String>()));
    let summary = if malware { String::new() } else { line(record.summary).or_else(|| line(record.details)).unwrap_or_default() };
    let cves: Vec<String> = if malware { Vec::new() } else { record.aliases.into_iter().filter(|a| a.starts_with("CVE-")).collect() };
    let mut entries: Vec<Entry> = Vec::new();
    for a in record.affected {
        let Some(package) = a.package else { continue };
        let Some(eco) = ALL.iter().copied().find(|e| !e.osv().is_empty() && e.osv() == package.ecosystem) else { continue };
        let name = eco.normalize(&package.name);
        let ranges = a.ranges.into_iter().filter(|r| r.kind != "GIT").flat_map(|r| ranges(r.events)).collect::<Vec<_>>();
        // The version list repeats what the ranges say, so keep it only when there are none.
        let versions = if ranges.is_empty() { a.versions } else { Vec::new() };
        match entries.iter_mut().find(|e| e.eco.id() == eco.id() && e.package == name) {
            Some(e) => {
                e.advisory.ranges.extend(ranges);
                e.advisory.versions.extend(versions);
            }
            None => entries.push(Entry { eco, package: name, advisory: Advisory { id: id.clone(), malware, severity, ranges, versions, summary: summary.clone(), cves: cves.clone() } }),
        }
    }
    Ok(Parsed { id, entries })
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
pub fn read_archive(path: &Path, mut each: impl FnMut(Parsed)) -> io::Result<usize> {
    let archive = zip::ZipArchive::new(Shared { file: File::open(path)?.into(), at: 0, buffer: Vec::new(), start: 0 }).map_err(io::Error::other)?;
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
                        match parse(&json) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::by_id;

    #[test]
    fn an_update_must_clear_every_problem() {
        let eco = guardian_registry::by_id("npm").unwrap();
        let bad = |from: &str, end: End| Advisory { id: String::new(), malware: false, severity: Severity::Low, ranges: vec![(from.into(), end)], versions: vec![], summary: String::new(), cves: vec![] };
        let a = bad("", End::Fixed("1.2.0".into()));
        let b = bad("1.1.0", End::Fixed("1.4.0".into()));
        assert_eq!(update_to(eco, &[a.clone(), b.clone()], "1.0.0").as_deref(), Some("1.4.0"));
        assert_eq!(update_to(eco, &[a.clone(), bad("1.2.0", End::Open)], "1.0.0"), None);
        assert_eq!(update_to(eco, &[a, b], "1.4.0"), None, "nothing to do");
    }

    #[test]
    fn ranges_and_fixes() {
        let p = parse(br#"{"id":"GHSA-1","details":"x","affected":[{"package":{"ecosystem":"npm","name":"a"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.2.3"},{"introduced":"2.0.0"},{"last_affected":"2.1.0"}]}],"versions":["9.9.9"]},{"package":{"ecosystem":"Go","name":"b"}}],"database_specific":{"severity":"HIGH","cwe_ids":["CWE-79"]}}"#).unwrap();
        assert_eq!(p.entries.len(), 1);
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
    fn malware_and_withdrawn() {
        let p = parse(br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"PyPI","name":"My_Pkg"},"versions":["1.0"]}]}"#).unwrap();
        assert!(p.entries[0].advisory.malware && p.entries[0].package == "my-pkg");
        assert!(p.entries[0].advisory.affects(by_id("pypi").unwrap(), "1.0.0"));
        assert!(parse(br#"{"id":"MAL-1","withdrawn":"2024-01-01T00:00:00Z","affected":[]}"#).unwrap().entries.is_empty());
    }
}

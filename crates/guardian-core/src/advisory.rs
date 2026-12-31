//! OSV records, reduced to what decisions need.

use guardian_registry::{ALL, Ecosystem};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{
    borrow::Cow,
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
}

/// Goes up when more of a record is kept. Then everything is loaded once more.
pub const FORM: &str = "3";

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
    /// The reports that a record of a distribution, such as Homebrew, is about.
    #[serde(default)]
    upstream: Vec<String>,
    #[serde(borrow, default)]
    severity: Vec<Score<'a>>,
    #[serde(borrow)]
    withdrawn: Option<Cow<'a, str>>,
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
        // The worst, when the versions of the standard disagree.
        _ => record.severity.iter().map(|s| rated(&s.score)).max().unwrap_or_default(),
    };
    // CWE-506 is "embedded malicious code".
    let malware = id.starts_with("MAL-") || specific.and_then(|s| s.cwe_ids).is_some_and(|c| c.iter().any(|c| c == "CWE-506"));
    let line = |t: Option<Cow<str>>| {
        t.and_then(|t| {
            t.lines().map(|l| l.trim_matches(['#', ' '])).find(|l| !l.is_empty()).map(|l| l.chars().take(200).collect::<String>())
        })
    };
    let summary = if malware { String::new() } else { line(record.summary).or_else(|| line(record.details)).unwrap_or_default() };
    let cves: Vec<String> =
        if malware { Vec::new() } else { record.aliases.into_iter().chain(record.upstream).filter(|a| a.starts_with("CVE-")).collect() };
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
                advisory: Advisory { id: id.clone(), malware, severity, ranges, versions, summary: summary.clone(), cves: cves.clone() },
            }),
        }
    }
    Ok(Parsed { id, entries })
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

/// Reads one file with all records, `{"advisories": {"package": [record, …], …}}`, one record at a time. Returns the
/// number of records that could not be read.
pub fn read_list(path: &Path, each: impl FnMut(Parsed)) -> io::Result<usize> {
    let mut file = io::BufReader::with_capacity(1 << 18, File::open(path)?);
    let packed = file.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let text: Box<dyn Read> = if packed { Box::new(flate2::bufread::GzDecoder::new(file)) } else { Box::new(file) };
    let mut list = List { each, bad: 0, read: 0 };
    let mut json = serde_json::Deserializer::from_reader(io::BufReader::with_capacity(1 << 18, text));
    list.deserialize(&mut json)?;
    json.end()?;
    // An empty answer must not look as if everything was fine now.
    if list.read == 0 { Err(io::Error::other("the list has no records")) } else { Ok(list.bad) }
}

struct List<F> {
    each: F,
    bad: usize,
    read: usize,
}

impl<'de, F: FnMut(Parsed)> DeserializeSeed<'de> for &mut List<F> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

/// Goes down through objects to the lists in them. Everything but the lists of records is skipped.
impl<'de, F: FnMut(Parsed)> Visitor<'de> for &mut List<F> {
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
            match parse(record.get().as_bytes()) {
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
        };
        let a = bad("", End::Fixed("1.2.0".into()));
        let b = bad("1.1.0", End::Fixed("1.4.0".into()));
        assert_eq!(update_to(eco, &[a.clone(), b.clone()], "1.0.0").as_deref(), Some("1.4.0"));
        assert_eq!(update_to(eco, &[a.clone(), bad("1.2.0", End::Open)], "1.0.0"), None);
        assert_eq!(update_to(eco, &[a, b], "1.4.0"), None, "nothing to do");
    }

    #[test]
    fn ranges_and_fixes() {
        let p = parse(br#"{"id":"GHSA-1","details":"x","affected":[{"package":{"ecosystem":"npm","name":"a"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"1.2.3"},{"introduced":"2.0.0"},{"last_affected":"2.1.0"}]}],"versions":["9.9.9"]},{"package":{"ecosystem":"Linux","name":"b"}}],"database_specific":{"severity":"HIGH","cwe_ids":["CWE-79"]}}"#).unwrap();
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
            assert_eq!(read_list(&path, |p| all.extend(p.entries)).unwrap(), 1, "one record is broken");
            let (a, eco) = (&all[0].advisory, by_id("homebrew").unwrap());
            assert_eq!(
                (all.len(), a.severity, all[1].advisory.severity, a.cves.as_slice()),
                (2, Severity::Critical, Severity::High, &["CVE-1".to_owned()][..])
            );
            assert!(a.affects(eco, "1.8") && !a.affects(eco, "1.8_1"));
            // A part of the file, or none, is not a list with fewer problems.
            for part in [&body[..body.len() / 2], b"", b"{}"] {
                std::fs::write(&path, part).unwrap();
                assert!(read_list(&path, |_| ()).is_err());
            }
        }
    }

    #[test]
    fn malware_and_withdrawn() {
        let p = parse(br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"PyPI","name":"My_Pkg"},"versions":["1.0"]}]}"#).unwrap();
        assert!(p.entries[0].advisory.malware && p.entries[0].package == "my-pkg");
        assert!(p.entries[0].advisory.affects(by_id("pypi").unwrap(), "1.0.0"));
        assert!(parse(br#"{"id":"MAL-1","withdrawn":"2024-01-01T00:00:00Z","affected":[]}"#).unwrap().entries.is_empty());
    }
}

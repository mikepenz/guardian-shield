//! Keeps the OSV advisories current with little traffic. The first time each ecosystem is downloaded as one archive.
//! After that only the top of the change list is read, which is sorted newest first, and then the changed records.
//!
//! An ecosystem that OSV does not have can name one file with all its records instead. That is loaded once a day, and
//! only on a Mac that uses the ecosystem, since it is large.
//!
//! OSV states no limit for these files but marks them as valid for an hour, so we never ask more often than that.
//!
//! The list of problems that are exploited right now comes from CISA, asked once a day.

use crate::{Error, Upstream, body::Body, now};
use bytes::Bytes;
use flate2::read::GzDecoder;
use guardian_core::{Store, advisory, advisory::Parsed, store::Alert};
use guardian_registry::{ALL, Ecosystem, List, exploited};
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use std::{
    io::{Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

pub const HOST: &str = "osv-vulnerabilities.storage.googleapis.com";
/// Setting with the seconds between updates.
pub const INTERVAL: &str = "advisory_interval";
const SHORTEST: i64 = 3600;
/// With more changes than this, the archive is the smaller download.
const MANY: usize = 2000;
/// Seconds between two looks at a list that is one large file.
const LIST_INTERVAL: i64 = 86_400;
const PARALLEL: usize = 16;

pub struct Sync {
    pub store: Arc<Store>,
    pub upstream: Upstream,
    /// Reads an archive into the database. The daemon does this in a separate process, since it needs much memory for a moment.
    pub import: Import,
}

pub type Import = Box<dyn Fn(Kind, &dyn Ecosystem, &Path) -> Result<(), Error> + Send + std::marker::Sync>;

/// What a downloaded file replaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Advisories,
    /// The checksums of downloads that do not pass through us.
    Checksums,
    /// One of the lists of warnings, by its key.
    Warnings(&'static str),
}

#[derive(Debug, PartialEq)]
pub enum Update {
    Unchanged,
    Changed(usize),
    Complete,
}

impl Sync {
    pub fn interval(&self) -> i64 {
        self.store.setting(INTERVAL).ok().flatten().unwrap_or(SHORTEST).max(SHORTEST)
    }

    /// Updates forever and reports what was used and turned out to be bad.
    pub async fn run(self, alert: impl Fn(Vec<Alert>)) {
        loop {
            // What is kept of a record changed, so do not wait for the next round.
            let old = ALL.iter().any(|e| !self.complete(*e) || e.warning_lists().iter().any(|l| !self.list_complete(*e, l)));
            let last =
                if old { 0 } else { self.store.state("osv_checked").ok().flatten().and_then(|t| t.parse::<i64>().ok()).unwrap_or(0) };
            // The clock was wrong then.
            let last = if last > now() { 0 } else { last };
            // Short steps, so that a changed setting, or time spent asleep, counts soon.
            let wait = (last + self.interval() - now()).clamp(0, 60);
            if wait > 0 {
                tokio::time::sleep(Duration::from_secs(wait as u64)).await;
                continue;
            }
            match self.update_all().await {
                Ok(alerts) => {
                    if !alerts.is_empty() {
                        alert(alerts);
                    }
                }
                Err(e) => {
                    guardian_log::warn!("advisories could not be updated: {e}");
                    tokio::time::sleep(Duration::from_secs(300)).await;
                }
            }
        }
    }

    pub async fn update_all(&self) -> Result<Vec<Alert>, Error> {
        let mut failed = None;
        for eco in ALL.iter().filter(|e| self.wanted(**e)) {
            if let Err(e) = self.update(*eco).await {
                failed = Some(format!("{}: {e}", eco.name()));
            }
        }
        for eco in ALL {
            if let Err(e) = self.checksums(*eco).await {
                failed = Some(format!("{}: {e}", eco.name()));
            }
            for list in eco.warning_lists() {
                if let Err(e) = self.warnings(*eco, list).await {
                    failed = Some(format!("{}: {e}", eco.name()));
                }
            }
        }
        // It only changes the order, so its failure does not hold up the rest.
        if let Err(e) = self.exploited().await {
            guardian_log::warn!("the list of exploited problems could not be updated: {e}");
        }
        let alerts = tokio::task::block_in_place(|| self.store.find_alerts(now()))?;
        match failed {
            Some(e) if alerts.is_empty() => Err(e.into()),
            _ => {
                self.store.set_state("osv_checked", &now().to_string())?;
                Ok(alerts)
            }
        }
    }

    fn wanted(&self, eco: &dyn Ecosystem) -> bool {
        !eco.osv().is_empty() && self.needed(eco)
    }

    /// Whether what is known about an ecosystem is worth fetching on this Mac.
    fn needed(&self, eco: &dyn Ecosystem) -> bool {
        !eco.only_if_used() || self.store.is_used(eco).unwrap_or(true)
    }

    fn list_complete(&self, eco: &dyn Ecosystem, list: &List) -> bool {
        !self.needed(eco) || self.store.state(&list_state("form", eco, list)).ok().flatten().as_deref() == Some(advisory::FORM)
    }

    /// Whether the stored records have everything that this version reads.
    fn complete(&self, eco: &dyn Ecosystem) -> bool {
        !self.wanted(eco) || self.store.state(&format!("osv_form:{}", eco.id())).ok().flatten().as_deref() == Some(advisory::FORM)
    }

    pub async fn update(&self, eco: &dyn Ecosystem) -> Result<Update, Error> {
        if let Some(url) = eco.advisory_file() {
            return self.list(eco, url).await;
        }
        let (key, tag_key) = (format!("osv_seen:{}", eco.id()), format!("osv_etag:{}", eco.id()));
        let seen = if self.complete(eco) { self.store.state(&key)? } else { None };
        let etag = if seen.is_some() { self.store.state(&tag_key)? } else { None };
        let mut size = 32 << 10;
        let (ids, newest, tag) = loop {
            let mut request = Request::get(osv_url(eco, "modified_id.csv")).header(header::RANGE, format!("bytes=0-{}", size - 1));
            if let Some(e) = &etag {
                request = request.header(header::IF_NONE_MATCH, e);
            }
            let r = self.upstream.send(request.body(Body::Empty)?).await?;
            if r.status() == StatusCode::NOT_MODIFIED {
                return Ok(Update::Unchanged);
            }
            // The whole file is there when it is smaller than the part we asked for.
            let whole = match r.status() {
                StatusCode::PARTIAL_CONTENT => r
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|c| c.to_str().ok()?.rsplit('/').next()?.parse::<usize>().ok())
                    .is_some_and(|n| n <= size),
                StatusCode::OK => true,
                s => return Err(format!("the change list answered {s}").into()),
            };
            let tag = r.headers().get(header::ETAG).and_then(|e| e.to_str().ok()).map(str::to_owned);
            let text = Limited::new(r.into_body(), 64 << 20).collect().await?.to_bytes();
            let text = String::from_utf8_lossy(&text);
            let (ids, newest, reached) = changes(&text, seen.as_deref(), whole);
            if reached || seen.is_none() || ids.len() > MANY {
                break (ids, newest, tag);
            }
            size *= 8;
        };
        let newest = newest.ok_or("the change list is empty")?;
        let result = if seen.is_none() || ids.len() > MANY {
            self.archive(eco).await?;
            self.store.set_state(&format!("osv_form:{}", eco.id()), advisory::FORM)?;
            Update::Complete
        } else {
            let n = ids.len();
            self.records(eco, ids).await?;
            Update::Changed(n)
        };
        // Only now, so that an interrupted update starts again from the same place.
        self.store.set_state(&key, &newest)?;
        self.store.set_state(&tag_key, &tag.unwrap_or_default())?;
        Ok(result)
    }

    /// One file with all records.
    async fn list(&self, eco: &dyn Ecosystem, url: &str) -> Result<Update, Error> {
        let keys = [format!("osv_seen:{}", eco.id()), format!("osv_etag:{}", eco.id())];
        let update = self.daily(Kind::Advisories, eco, url, &keys, self.complete(eco)).await?;
        if update == Update::Complete {
            self.store.set_state(&format!("osv_form:{}", eco.id()), advisory::FORM)?;
        }
        Ok(update)
    }

    /// One list of warnings, besides what OSV has.
    pub async fn warnings(&self, eco: &dyn Ecosystem, list: &List) -> Result<Update, Error> {
        if !self.needed(eco) {
            return Ok(Update::Unchanged);
        }
        let keys = [list_state("seen", eco, list), list_state("etag", eco, list)];
        let update = self.daily(Kind::Warnings(list.key), eco, list.url, &keys, self.list_complete(eco, list)).await?;
        if update == Update::Complete {
            self.store.set_state(&list_state("form", eco, list), advisory::FORM)?;
        }
        Ok(update)
    }

    /// The list to compare downloads with that went past us, only while there are some.
    async fn checksums(&self, eco: &dyn Ecosystem) -> Result<(), Error> {
        let Some(outside) = eco.outside() else { return Ok(()) };
        if self.store.has_outside(eco)? {
            let keys = [format!("sums_seen:{}", eco.id()), format!("sums_etag:{}", eco.id())];
            if self.daily(Kind::Checksums, eco, outside.list, &keys, true).await? == Update::Complete {
                self.store.listed_changed();
            }
        }
        Ok(())
    }

    /// Replaces the list of exploited problems, if it changed.
    async fn exploited(&self) -> Result<(), Error> {
        let keys = ["exploited_seen".to_owned(), "exploited_etag".to_owned()];
        let known = !self.store.exploited()?.is_empty();
        let Some(r) = self.ask_daily(exploited::URL, &keys, known).await? else { return Ok(()) };
        if r.status() != StatusCode::NOT_MODIFIED {
            if r.status() != StatusCode::OK {
                return Err(format!("the list answered {}", r.status()).into());
            }
            let tag = etag(&r);
            let packed = r.headers().get(header::CONTENT_ENCODING).is_some_and(|e| e == "gzip");
            let body = Limited::new(r.into_body(), 32 << 20).collect().await?.to_bytes();
            let all = exploited::parse(&unpack(&body, packed)?).ok_or("the list could not be read")?;
            tokio::task::block_in_place(|| self.store.set_exploited(&all))?;
            self.store.set_state(&keys[1], &tag)?;
        }
        self.store.set_state(&keys[0], &now().to_string())?;
        Ok(())
    }

    /// Asks at most once a day for a file that replaces what is known, and loads it if it changed. `keys` keep when it
    /// was asked for and which one is known. `complete` is false when it has to be read again anyway.
    async fn daily(&self, kind: Kind, eco: &dyn Ecosystem, url: &str, keys: &[String; 2], complete: bool) -> Result<Update, Error> {
        let Some(r) = self.ask_daily(url, keys, complete).await? else { return Ok(Update::Unchanged) };
        let update = if r.status() == StatusCode::NOT_MODIFIED {
            Update::Unchanged
        } else {
            let tag = etag(&r);
            self.replace(kind, eco, r).await?;
            self.store.set_state(&keys[1], &tag)?;
            Update::Complete
        };
        self.store.set_state(&keys[0], &now().to_string())?;
        Ok(update)
    }

    /// The answer to such a question, or `None` if it was asked for less than a day ago.
    async fn ask_daily(&self, url: &str, keys: &[String; 2], complete: bool) -> Result<Option<http::Response<Incoming>>, Error> {
        let [at_key, tag_key] = keys;
        let mut request = Request::get(url).header(header::ACCEPT_ENCODING, "gzip");
        if complete {
            let at = self.store.state(at_key)?.and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
            if (at..at + LIST_INTERVAL).contains(&now()) {
                return Ok(None);
            }
            if let Some(tag) = self.store.state(tag_key)?.filter(|t| !t.is_empty()) {
                request = request.header(header::IF_NONE_MATCH, tag);
            }
        }
        Ok(Some(self.upstream.send(request.body(Body::Empty)?).await?))
    }

    async fn archive(&self, eco: &dyn Ecosystem) -> Result<(), Error> {
        let r = self.upstream.send(Request::get(osv_url(eco, "all.zip")).body(Body::Empty)?).await?;
        self.replace(Kind::Advisories, eco, r).await
    }

    /// Replaces all records of an ecosystem with the ones in an answer.
    async fn replace(&self, kind: Kind, eco: &dyn Ecosystem, mut r: http::Response<Incoming>) -> Result<(), Error> {
        let (name, most) = match kind {
            Kind::Advisories => (format!("osv-{}", eco.id()), usize::MAX),
            Kind::Checksums => (format!("sums-{}", eco.id()), usize::MAX),
            Kind::Warnings(key) => {
                let list = eco.warning_lists().iter().find(|l| l.key == key).ok_or("unknown list")?;
                (format!("list-{}-{key}", eco.id()), list.largest)
            }
        };
        let path = self.store.path().with_file_name(name);
        let result = async {
            if r.status() != StatusCode::OK {
                return Err(format!("the archive answered {}", r.status()).into());
            }
            let mut file = std::io::BufWriter::with_capacity(1 << 18, std::fs::File::create(&path)?);
            let mut size = 0;
            while let Some(frame) = r.body_mut().frame().await {
                if let Ok(data) = frame?.into_data() {
                    size += data.len();
                    if size > most {
                        return Err("the file is larger than it should be".into());
                    }
                    file.write_all(&data)?;
                }
            }
            file.into_inner().map_err(|e| e.into_error())?;
            tokio::task::block_in_place(|| (self.import)(kind, eco, &path))
        }
        .await;
        let _ = std::fs::remove_file(path);
        self.store.advisories_changed();
        result
    }

    async fn records(&self, eco: &dyn Ecosystem, ids: Vec<String>) -> Result<(), Error> {
        let mut all = Vec::with_capacity(ids.len());
        let since = self.store.text_since()?;
        for ids in ids.chunks(PARALLEL) {
            let mut tasks = tokio::task::JoinSet::new();
            for id in ids {
                let (upstream, url, id) = (self.upstream.clone(), osv_url(eco, &format!("{id}.json")), id.clone());
                let since = since.clone();
                tasks.spawn(async move { record(&upstream, &url, id, &since).await });
            }
            while let Some(r) = tasks.join_next().await {
                all.push(r??);
            }
        }
        if !all.is_empty() {
            tokio::task::block_in_place(|| self.store.update_advisories(&all))?;
        }
        Ok(())
    }
}

/// Whether everything that is known about an ecosystem was downloaded at least once, from OSV and from its lists. Until
/// then, nothing found against something does not say that nothing is known.
pub fn loaded(store: &Store, eco: &dyn Ecosystem) -> bool {
    let full = |key: String| store.state(&key).ok().flatten().as_deref() == Some(advisory::FORM);
    (eco.osv().is_empty() || full(format!("osv_form:{}", eco.id()))) && eco.warning_lists().iter().all(|l| full(list_state("form", eco, l)))
}

/// Where OSV has a file of an ecosystem.
fn osv_url(eco: &dyn Ecosystem, file: &str) -> String {
    format!("https://{HOST}/{}/{file}", eco.osv_folder())
}

/// Where something about a list is kept.
fn list_state(what: &str, eco: &dyn Ecosystem, list: &List) -> String {
    format!("list_{what}:{}:{}", eco.id(), list.key)
}

pub(crate) fn etag<B>(r: &http::Response<B>) -> String {
    r.headers().get(header::ETAG).and_then(|e| e.to_str().ok()).unwrap_or_default().to_owned()
}

/// What the list says, within a limit, as a small packed file can stand for a huge one.
pub(crate) fn unpack(body: &[u8], packed: bool) -> std::io::Result<Vec<u8>> {
    if !packed {
        return Ok(body.to_vec());
    }
    let mut out = Vec::new();
    GzDecoder::new(body).take(64 << 20).read_to_end(&mut out)?;
    Ok(out)
}

async fn record(upstream: &Upstream, url: &str, id: String, since: &str) -> Result<Parsed, Error> {
    let r = upstream.send(Request::get(url).body(Body::Empty)?).await?;
    match r.status() {
        StatusCode::OK => {
            let json: Bytes = Limited::new(r.into_body(), 16 << 20).collect().await?.to_bytes();
            Ok(advisory::parse_since(&json, since)?)
        }
        // Removed records count as withdrawn.
        StatusCode::NOT_FOUND => Ok(Parsed { id, entries: Vec::new(), text: None }),
        s => Err(format!("{id} answered {s}").into()),
    }
}

/// Ids changed after `seen`, the newest time, and whether the list was read far enough.
fn changes(text: &str, seen: Option<&str>, whole: bool) -> (Vec<String>, Option<String>, bool) {
    // Without the `Z`, a time with fewer decimals sorts before one with more, as it should.
    let time = |t: &str| t.trim_end_matches('Z').to_owned();
    let (mut ids, mut newest, seen) = (Vec::new(), None, seen.map(time));
    // The last line can be cut off.
    let complete = if whole { text } else { text.rsplit_once('\n').map_or("", |t| t.0) };
    for line in complete.lines() {
        let Some((at, id)) = line.split_once(',') else { continue };
        newest.get_or_insert_with(|| at.to_owned());
        if seen.as_ref().is_some_and(|s| time(at) <= *s) {
            return (ids, newest, true);
        }
        // The id becomes part of an address.
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)) {
            ids.push(id.to_owned());
        }
    }
    (ids, newest, whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_not_always_named_like_the_ecosystem() {
        let url = |id: &str| osv_url(guardian_registry::by_id(id).unwrap(), "all.zip");
        assert_eq!(url("openvsx"), format!("https://{HOST}/VSCode/all.zip"));
        assert_eq!(url("vscode"), url("openvsx"));
        assert_eq!(url("npm"), format!("https://{HOST}/npm/all.zip"));
        assert_eq!(url("swift"), format!("https://{HOST}/SwiftURL/all.zip"));
    }

    #[test]
    fn reads_only_what_is_new() {
        let text = "2026-01-03T00:00:00.5Z,C\n2026-01-03T00:00:00Z,B\n2026-01-02T00:00:00Z,A\n2026-01-01T0";
        let ids = |seen, whole| {
            let (ids, newest, reached) = changes(text, seen, whole);
            assert_eq!(newest.as_deref(), Some("2026-01-03T00:00:00.5Z"));
            (ids.join(""), reached)
        };
        assert_eq!(ids(Some("2026-01-02T00:00:00Z"), false), ("CB".into(), true));
        assert_eq!(ids(Some("2026-01-03T00:00:00Z"), false), ("C".into(), true));
        assert_eq!(ids(Some("2026-01-03T00:00:00.5Z"), false), (String::new(), true));
        assert_eq!(ids(Some("2025-01-01T00:00:00Z"), false), ("CBA".into(), false));
        assert!(ids(None, true).1);
    }
}

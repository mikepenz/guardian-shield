//! Answers registry requests. Three kinds matter:
//! - A listing: fetched once, stored, and rewritten without the versions the policy blocks.
//! - A package file: checked, then streamed while its checksum is verified.
//! - Anything else: passed on unchanged.
//!
//! Everything found out is kept: listings with their ETag, dates and checksums for good. A package that was checked
//! before needs no request but its own.

use crate::{
    Error, Upstream,
    body::{Body, Checked as CheckedBody},
    digest,
    mirror::{Mirror, Target},
    now,
};
use bytes::Bytes;
use flate2::read::GzDecoder;
use guardian_core::{
    Date, Reason, Store, Verdict,
    store::{Checked, Event, HELD, Listing as Stored},
};
use guardian_registry::{Algorithm, Dates, Ecosystem, Listing, Request as Kind, classify};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{self, AUTHORIZATION},
};
use http_body_util::{BodyExt, Limited};
use hyper::{body::Incoming, ext::ReasonPhrase};
use std::{
    collections::HashMap,
    io::Read,
    sync::{
        Arc, Mutex, RwLock, Weak,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Semaphore, SemaphorePermit};

/// Larger listings do not exist; this only protects against a broken server.
const MAX_LISTING: usize = 256 << 20;
/// Memory for listings that are ready to send. The rest is read from the database.
const MEMORY: usize = 16 << 20;
/// MB of unpacked listings that may exist at once.
const UNPACKED: u32 = 24;
/// Answered here and never sent on, to check that connections arrive.
pub const HEALTH: &str = "/-/guardian-shield";
pub const HEALTHY: &str = "Guardian Shield";
/// Seconds without a request until memory is given back.
const IDLE: i64 = 20;
/// Publish dates to look up at once, and in total, for a repository without dates in its listing.
const PROBES: usize = 12;

/// Who sent a request. Asked only when a package is downloaded, and at that moment, since one connection of a build
/// daemon can serve several projects.
pub trait Origin: Send + Sync {
    /// Project folder and tool, empty when not known.
    fn resolve(&self) -> (String, String);
}

/// For connections we know nothing about.
pub struct Unknown;
impl Origin for Unknown {
    fn resolve(&self) -> (String, String) {
        Default::default()
    }
}

pub struct Engine {
    pub store: Arc<Store>,
    upstream: Upstream,
    ready: Mutex<Ready>,
    flights: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    unpacking: Semaphore,
    /// When something was last asked. 0 once memory was given back.
    active: AtomicI64,
    /// By host of the public registry.
    mirrors: RwLock<HashMap<&'static str, Arc<Mirror>>>,
}

#[derive(Default)]
struct Ready {
    entries: HashMap<String, (Arc<Served>, u64)>,
    size: usize,
    clock: u64,
}

/// A listing after the policy was applied.
struct Served {
    body: Bytes,
    etag: HeaderValue,
    /// Why versions or files are missing.
    blocked: HashMap<String, Reason>,
    dates: Known,
    epoch: u64,
    fresh_until: i64,
    /// When a hidden version becomes old enough, or an approval ends.
    valid_until: i64,
    /// The newest version, if it is hidden only because of its age, with its date.
    held: Option<(String, i64)>,
}

enum Known {
    /// The usual case for npm: nothing changed for a while.
    All(Date),
    Each(HashMap<String, Date>),
}

/// What a listing request is about.
struct Query<'a> {
    eco: &'static dyn Ecosystem,
    host: &'a str,
    path: &'a str,
    package: &'a str,
    accept: &'static str,
    /// Of the client. Never set together with a mirror, which has its own.
    auth: Option<&'a HeaderValue>,
    mirror: Option<Target>,
}

impl Query<'_> {
    fn key(&self) -> String {
        match &self.mirror {
            Some(t) => format!("{}|{}", t.url, self.accept),
            None => format!("{}{}|{}", self.host, self.path, self.accept),
        }
    }
    /// The content as the public registry would have it.
    fn read(&self, l: &Stored) -> Result<Bytes, Error> {
        let body = unpack(l)?;
        if self.mirror.is_none() {
            return Ok(body);
        }
        Ok(self.eco.localize(&body).ok_or("the listing cannot be read")?.into_owned().into())
    }
    /// Where looked up dates belong to.
    fn source(&self) -> &str {
        self.mirror.as_ref().map_or(self.host, Target::source)
    }
}

enum Fetched {
    Listing(Stored),
    /// Not a listing: the registry's own answer, such as "not found".
    Answer(StatusCode, HeaderMap, Bytes),
}

enum Outcome {
    Served(Arc<Served>),
    Answer(StatusCode, HeaderMap, Bytes),
}

fn guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(store: Arc<Store>, upstream: Upstream) -> Arc<Self> {
        Arc::new(Self { store, upstream, ready: Mutex::default(), flights: Mutex::default(), unpacking: Semaphore::new(UNPACKED as usize), active: AtomicI64::new(0), mirrors: RwLock::default() })
    }

    /// Lets a mirror stand in for a public registry, named by its first host. `None` goes back to the public one.
    pub fn set_mirror(&self, registry: &str, mirror: Option<Mirror>) -> Result<(), Error> {
        let known = guardian_registry::ALL.iter().flat_map(|e| e.registries()).find(|r| r.hosts[0] == registry);
        let (known, mirror) = (known.ok_or("mirrors are not supported for this registry")?, mirror.map(Arc::new));
        let mut mirrors = self.mirrors.write().unwrap_or_else(|e| e.into_inner());
        for host in known.hosts {
            match &mirror {
                Some(m) => drop(mirrors.insert(host, m.clone())),
                None => drop(mirrors.remove(host)),
            }
        }
        Ok(())
    }

    /// Asks a mirror for its own address, to find out whether it can be reached and accepts the login.
    pub async fn try_mirror(&self, registry: &str) -> Result<(), Error> {
        let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(registry).cloned();
        let Some(mirror) = mirror else { return Ok(()) };
        // Many have no page there, so a missing one is fine.
        let status = Target::new(mirror, "").send(&self.upstream, &Method::GET, &HeaderMap::new()).await.map_err(|e| chain(&*e))?.status();
        if status.is_server_error() { Err(format!("the mirror has a problem of its own ({status})").into()) } else { Ok(()) }
    }

    fn mirror(&self, eco: &dyn Ecosystem, host: &str, path: &str) -> Option<Target> {
        let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host)?.clone();
        Some(Target::new(mirror, &eco.mirror_path(host, path)?))
    }

    /// Where a mirror has a file. The outer `None` means there is no mirror, the inner one that it does not have it.
    async fn mirrored_file(&self, eco: &'static dyn Ecosystem, host: &str, path: &str, item: &Item) -> Result<Option<Option<Target>>, Error> {
        if let Some(t) = self.mirror(eco, host, path) {
            return Ok(Some(Some(t)));
        }
        let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host).cloned();
        let (Some(mirror), Some(index)) = (mirror, eco.mirror_index(&item.package)) else { return Ok(None) };
        let index = Target::new(mirror, &index);
        let query = Query { eco, host, path, package: &item.package, accept: eco.listing_accept(""), auth: None, mirror: Some(index.clone()) };
        let Fetched::Listing(l) = self.fetch(&query.key(), &query, None).await? else { return Ok(Some(None)) };
        let link = tokio::task::block_in_place(|| Ok::<_, Error>(eco.mirror_file(&unpack(&l)?, &item.version, &item.file)))?;
        Ok(Some(link.map(|l| index.link(&l)).transpose()?))
    }

    fn query<'a>(&self, eco: &'static dyn Ecosystem, host: &'a str, path: &'a str, package: &'a str, accept: &'static str, auth: Option<&'a HeaderValue>) -> Query<'a> {
        let mirror = self.mirror(eco, host, path);
        Query { eco, host, path, package, accept, auth: auth.filter(|_| mirror.is_none()), mirror }
    }

    /// Gives memory back once nothing was asked for a while. The database still has every listing.
    pub async fn trim(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(IDLE as u64)).await;
            let last = self.active.load(Ordering::Relaxed);
            if last != 0 && now() - last >= IDLE && self.active.compare_exchange(last, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                *guard(&self.ready) = Ready::default();
                crate::allocator::release();
            }
        }
    }

    /// Never fails: every problem becomes an answer that says what is wrong.
    pub async fn handle(self: &Arc<Self>, eco: &'static dyn Ecosystem, host: &'static str, origin: &Arc<dyn Origin>, request: Request<Incoming>) -> Response<Body> {
        self.active.store(now(), Ordering::Relaxed);
        let path = request.uri().path_and_query().map_or("/", |p| p.as_str()).to_owned();
        if path == HEALTH {
            return Response::new(Bytes::from_static(HEALTHY.as_bytes()).into());
        }
        let read = matches!(*request.method(), Method::GET | Method::HEAD);
        let kind = if read { classify(eco, host, &path) } else { Kind::Other };
        let result = match kind {
            Kind::Listing { package, checksum } => self.listing(eco, host, &path, &package, checksum, request.headers(), origin).await,
            Kind::Artifact { package, version, file } => self.artifact(eco, host, &path, Item { package, version, file }, origin, request).await,
            Kind::Other if let Some(text) = eco.constant(host, &path) => Ok(Response::new(Bytes::from_static(text.as_bytes()).into())),
            Kind::Other => self.forward(self.mirror(eco, host, &path), host, &path, request).await.map(|r| r.map(Body::Stream)),
            Kind::Unrecognized => Ok(refuse(&Reason::Unrecognized.explain(eco.name(), "", "", now()))),
        };
        result.unwrap_or_else(|e| {
            guardian_log::warn!(host, ecosystem = eco.id(), "a request failed: {}", chain(&*e));
            let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host).filter(|_| read).cloned();
            let place = mirror.map_or_else(|| host.to_owned(), |m| format!("{}, the mirror for {host}", m.host()));
            message(StatusCode::BAD_GATEWAY, &format!("Guardian Shield could not use {place}: {}", chain(&*e)))
        })
    }

    async fn forward(&self, mirror: Option<Target>, host: &str, path: &str, request: Request<Incoming>) -> Result<Response<Incoming>, Error> {
        let (parts, body) = request.into_parts();
        // Mirrors are for reading. Publishing goes where the tool wants it to go.
        if matches!(parts.method, Method::GET | Method::HEAD)
            && let Some(target) = mirror
        {
            let mut response = target.send(&self.upstream, &parts.method, &parts.headers).await?;
            strip(response.headers_mut());
            *response.version_mut() = http::Version::default();
            return Ok(response);
        }
        let mut out = Request::builder().method(parts.method).uri(format!("https://{host}{path}")).body(Body::Stream(body))?;
        *out.headers_mut() = parts.headers;
        strip(out.headers_mut());
        let mut response = self.upstream.send(out).await?;
        strip(response.headers_mut());
        *response.version_mut() = http::Version::default();
        Ok(response)
    }

    #[allow(clippy::too_many_arguments)]
    async fn listing(&self, eco: &'static dyn Ecosystem, host: &str, path: &str, package: &str, checksum: Option<Algorithm>, headers: &HeaderMap, origin: &Arc<dyn Origin>) -> Result<Response<Body>, Error> {
        let client_accept = headers.get(header::ACCEPT).and_then(|a| a.to_str().ok()).unwrap_or("*/*");
        let path = if checksum.is_some() { path.rsplit_once('.').map_or(path, |p| p.0) } else { path };
        let query = self.query(eco, host, path, package, eco.listing_accept(client_accept), headers.get(AUTHORIZATION));
        let served = match self.served(&query).await? {
            Outcome::Served(s) => s,
            Outcome::Answer(status, headers, body) => {
                let mut r = Response::new(body.into());
                *r.status_mut() = status;
                *r.headers_mut() = headers;
                return Ok(r);
            }
        };
        if let Some((version, published)) = &served.held {
            let (project, tool) = origin.resolve();
            self.store.record(Event { at: now(), eco: eco.id(), package: package.into(), version: version.clone(), result: HELD, project, tool, published: Some(*published), ..Default::default() });
        }
        if let Some(a) = checksum {
            // The registry's checksum is for the unchanged listing. MD5 is optional, clients try another one.
            return Ok(digest::hex(a, &served.body).map_or_else(|| message(StatusCode::NOT_FOUND, "not available"), |h| Response::new(Bytes::from(h).into())));
        }
        let mut response = Response::new(Body::Empty);
        let h = response.headers_mut();
        // Clients ask every time, which costs no network here, so an approval works on the next run.
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        h.insert(header::VARY, HeaderValue::from_static("accept"));
        h.insert(header::ETAG, served.etag.clone());
        if headers.get(header::IF_NONE_MATCH).is_some_and(|c| c == served.etag) {
            *response.status_mut() = StatusCode::NOT_MODIFIED;
            return Ok(response);
        }
        let (body, kind) = match eco.present(&served.body, client_accept) {
            Some((body, kind)) => (body.into(), kind),
            None => (served.body.clone(), content_type(query.accept, path)),
        };
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        *response.body_mut() = body.into();
        Ok(response)
    }

    /// The rewritten listing, from memory if possible. Requests for the same listing wait for one fetch.
    async fn served(&self, q: &Query<'_>) -> Result<Outcome, Error> {
        let key = q.key();
        if let Some(s) = self.recall(&key) {
            return Ok(Outcome::Served(s));
        }
        let flight = {
            let mut flights = guard(&self.flights);
            if flights.len() > 1024 {
                flights.retain(|_, f| f.strong_count() > 0);
            }
            let existing = flights.get(&key).and_then(Weak::upgrade);
            existing.unwrap_or_else(|| {
                let new = Arc::default();
                flights.insert(key.clone(), Arc::downgrade(&new));
                new
            })
        };
        let _turn = flight.lock().await;
        if let Some(s) = self.recall(&key) {
            return Ok(Outcome::Served(s));
        }
        // Without credentials first: public packages can then be shared by all, and a token is sent only when needed.
        let mut private = false;
        let mut fetched = self.fetch(&key, q, None).await?;
        if q.auth.is_some() && matches!(fetched, Fetched::Answer(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND, ..)) {
            private = true;
            fetched = self.fetch(&key, q, q.auth).await?;
        }
        let stored = match fetched {
            Fetched::Listing(l) => l,
            Fetched::Answer(s, h, b) => return Ok(Outcome::Answer(s, h, b)),
        };
        let served = Arc::new(self.decide(q, stored).await?);
        if !private {
            self.keep(key, &served);
        }
        Ok(Outcome::Served(served))
    }

    fn recall(&self, key: &str) -> Option<Arc<Served>> {
        let mut ready = guard(&self.ready);
        ready.clock += 1;
        let (clock, now) = (ready.clock, now());
        let (served, used) = ready.entries.get_mut(key)?;
        *used = clock;
        (served.epoch == self.store.epoch() && served.fresh_until > now && served.valid_until > now).then(|| served.clone())
    }

    fn keep(&self, key: String, served: &Arc<Served>) {
        let mut ready = guard(&self.ready);
        // A single huge listing would push out everything else. The database has it as well.
        if served.weight() > MEMORY / 4 {
            if let Some((old, _)) = ready.entries.remove(&key) {
                ready.size -= old.weight();
            }
            return;
        }
        ready.clock += 1;
        let clock = ready.clock;
        ready.size += served.weight();
        if let Some((old, _)) = ready.entries.insert(key, (served.clone(), clock)) {
            ready.size -= old.weight();
        }
        while ready.size > MEMORY {
            let Some(oldest) = ready.entries.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| k.clone()) else { break };
            if let Some((old, _)) = ready.entries.remove(&oldest) {
                ready.size -= old.weight();
            }
        }
    }

    /// The listing as the registry has it: from the database while fresh, else confirmed or replaced by the registry.
    async fn fetch(&self, key: &str, q: &Query<'_>, auth: Option<&HeaderValue>) -> Result<Fetched, Error> {
        let now = now();
        let stored = if auth.is_none() { tokio::task::block_in_place(|| self.store.listing(key))? } else { None };
        if let Some(s) = stored.as_ref().filter(|s| s.fresh_until > now) {
            return Ok(Fetched::Listing(s.clone()));
        }
        let mut request = Request::get(format!("https://{}{}", q.host, q.path)).header(header::ACCEPT, q.accept).header(header::ACCEPT_ENCODING, "gzip");
        if let Some(a) = auth {
            request = request.header(AUTHORIZATION, a);
        }
        if let Some(s) = &stored {
            if let Some(e) = &s.etag {
                request = request.header(header::IF_NONE_MATCH, e);
            } else if let Some(m) = &s.modified {
                request = request.header(header::IF_MODIFIED_SINCE, m);
            }
        }
        let request = request.header(header::USER_AGENT, AGENT).body(Body::Empty)?;
        let sent = match &q.mirror {
            Some(t) => t.send(&self.upstream, &Method::GET, request.headers()).await,
            None => self.upstream.send(request).await,
        };
        let response = match sent {
            Ok(r) if !r.status().is_server_error() => r,
            // Offline or the registry has a problem: what we have is still checked against the policy.
            other => match (stored, other) {
                (Some(s), _) => return Ok(Fetched::Listing(s)),
                (None, Ok(r)) => return answer(r).await,
                (None, Err(e)) => return Err(e),
            },
        };
        let fresh_until = now + freshness(response.headers());
        if response.status() == StatusCode::NOT_MODIFIED
            && let Some(mut s) = stored
        {
            s.fresh_until = fresh_until;
            self.store.refresh_listing(key, fresh_until, now);
            return Ok(Fetched::Listing(s));
        }
        if response.status() != StatusCode::OK {
            return answer(response).await;
        }
        let text = |n: HeaderName| response.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let mut listing = Stored {
            etag: text(header::ETAG),
            modified: text(header::LAST_MODIFIED),
            gzip: text(header::CONTENT_ENCODING).is_some_and(|e| e == "gzip"),
            fresh_until,
            body: Vec::new(),
        };
        listing.body = Limited::new(response.into_body(), MAX_LISTING).collect().await?.to_bytes().into();
        if auth.is_none() {
            // Stored as received, so there is no work to compress it again.
            self.store.save_listing(key, listing.clone(), now);
        }
        Ok(Fetched::Listing(listing))
    }

    /// Applies the policy to every version of a listing.
    async fn decide(&self, q: &Query<'_>, stored: Stored) -> Result<Served, Error> {
        let cutoff = now() - self.store.policy().min_age;
        // Unpacked listings can be 30 MB, so only a few exist at a time, and none while waiting for the network.
        let turn = self.room(&stored).await?;
        let (body, listing) = tokio::task::block_in_place(|| -> Result<_, Error> {
            let body = q.read(&stored)?;
            let listing = q.eco.parse(&body).ok_or("the listing cannot be read")?;
            Ok((body, listing))
        })?;
        if let Some(dates) = own_dates(&listing, cutoff)
            && (q.mirror.is_none() || !(0..dates.len()).any(|i| self.waits(q, &listing, i, dates[i])))
        {
            return tokio::task::block_in_place(|| self.apply(q, stored.fresh_until, body, listing, dates));
        }
        drop((body, turn));
        let mut dates = self.dates(q, &listing).await?;
        if q.mirror.is_some() && q.eco.dates() != Dates::Probe {
            self.correct(q, &listing, &mut dates).await;
        }
        let _turn = self.room(&stored).await?;
        tokio::task::block_in_place(|| self.apply(q, stored.fresh_until, q.read(&stored)?, listing, dates))
    }

    /// Waits until there is room to unpack a listing. One that needs all of it goes alone.
    async fn room(&self, l: &Stored) -> Result<SemaphorePermit<'_>, Error> {
        let mb = (l.body.len() * if l.gzip { 8 } else { 1 }) >> 20;
        Ok(self.unpacking.acquire_many((mb as u32 + 1).min(UNPACKED)).await?)
    }

    fn apply(&self, q: &Query<'_>, fresh_until: i64, body: Bytes, listing: Listing, dates: Vec<Date>) -> Result<Served, Error> {
        let (now, epoch, policy) = (now(), self.store.epoch(), self.store.policy());
        let advisories = self.store.advisories(q.eco, q.package)?;
        let (mut blocked, mut valid_until) = (HashMap::new(), policy.next_expiry(now).unwrap_or(i64::MAX));
        let hidden: Vec<bool> = listing
            .releases
            .iter()
            .zip(&dates)
            .map(|(r, date)| {
                let Verdict::Block(reason) = policy.evaluate(q.eco, q.package, &r.version, *date, &advisories, now) else { return false };
                if let Reason::TooNew { allowed_at, .. } = reason {
                    valid_until = valid_until.min(allowed_at);
                }
                blocked.insert(r.file.clone().unwrap_or_else(|| r.version.clone()), reason);
                true
            })
            .collect();
        let newest = |hide: bool| {
            let listed = listing.releases.iter().zip(&hidden).zip(&dates).filter(|((r, h), _)| **h == hide && !q.eco.is_preview(&r.version));
            listed.map(|((r, _), d)| (&r.version, *d)).max_by(|a, b| q.eco.compare(a.0, b.0))
        };
        let held = match newest(true).filter(|_| !blocked.is_empty()) {
            Some((v, Date::At(t))) if t > now - policy.min_age && newest(false).is_none_or(|(old, _)| q.eco.compare(v, old).is_gt()) => Some((v.clone(), t)),
            _ => None,
        };
        let body = if blocked.is_empty() { body } else { q.eco.hide(&body, &hidden).ok_or("the listing cannot be read")?.into() };
        let etag = digest::hex(Algorithm::Sha1, &body).unwrap_or_default();
        let dates = match dates.first() {
            Some(first) if dates.iter().all(|d| d == first) => Known::All(*first),
            _ => Known::Each(listing.releases.into_iter().zip(dates).map(|(r, d)| (r.file.unwrap_or(r.version), d)).collect()),
        };
        Ok(Served { body, etag: HeaderValue::from_str(&format!("\"{etag}\""))?, blocked, dates, epoch, fresh_until, valid_until, held })
    }

    /// Whether a version is held back only because of its date.
    fn waits(&self, q: &Query<'_>, listing: &Listing, i: usize, date: Date) -> bool {
        matches!(self.store.policy().evaluate(q.eco, q.package, &listing.releases[i].version, date, &[], now()), Verdict::Block(_))
    }

    /// Mirrors can report when they copied a package, which is later than its release. So the public registry is asked,
    /// but only if that decides something: names of trusted internal packages stay inside the company.
    async fn correct(&self, q: &Query<'_>, listing: &Listing, dates: &mut [Date]) {
        let waiting: Vec<usize> = (0..dates.len()).filter(|i| self.waits(q, listing, *i, dates[*i])).collect();
        if waiting.is_empty() {
            return;
        }
        let accept = if let Dates::Larger(a) = q.eco.dates() { a } else { q.accept };
        let public = Query { accept, mirror: None, auth: None, ..*q };
        let Ok(Fetched::Listing(l)) = self.fetch(&public.key(), &public, None).await else { return };
        let Ok(_turn) = self.room(&l).await else { return };
        let full = tokio::task::block_in_place(|| q.eco.parse(&unpack(&l).ok()?));
        let releases = full.map(|l| l.releases).unwrap_or_default();
        let known: HashMap<_, i64> = releases.iter().filter_map(|r| Some(((&r.version, &r.file), r.published?))).collect();
        for i in waiting {
            let r = &listing.releases[i];
            if let Some(at) = known.get(&(&r.version, &r.file)) {
                dates[i] = Date::At(*at);
            }
        }
    }

    /// Dates that the listing does not have itself.
    async fn dates(&self, q: &Query<'_>, listing: &Listing) -> Result<Vec<Date>, Error> {
        let mut dates: Vec<Date> = listing.releases.iter().map(|r| r.published.map_or(Date::Unknown, Date::At)).collect();
        match q.eco.dates() {
            Dates::Listed => {}
            Dates::Larger(accept) if accept != q.accept => {
                let larger = Query { accept, mirror: q.mirror.clone(), ..*q };
                let key = larger.key();
                let mut fetched = self.fetch(&key, &larger, None).await?;
                if q.auth.is_some() && matches!(fetched, Fetched::Answer(..)) {
                    fetched = self.fetch(&key, &larger, q.auth).await?;
                }
                if let Fetched::Listing(l) = fetched {
                    let _turn = self.room(&l).await?;
                    tokio::task::block_in_place(|| -> Result<(), Error> {
                        let full = q.eco.parse(&larger.read(&l)?).ok_or("the listing cannot be read")?;
                        let known: HashMap<&str, i64> = full.releases.iter().filter_map(|r| Some((r.version.as_str(), r.published?))).collect();
                        for (d, r) in dates.iter_mut().zip(&listing.releases).filter(|(d, _)| **d == Date::Unknown) {
                            *d = known.get(r.version.as_str()).map_or(Date::Unknown, |t| Date::At(*t));
                        }
                        Ok(())
                    })?;
                }
            }
            Dates::Larger(_) => {}
            Dates::Probe => self.probe(q, listing, &mut dates).await?,
        }
        Ok(dates)
    }

    /// Looks up single versions: the highest and the last listed, since those can be new. Others are left to the check at
    /// download time, which always happens.
    async fn probe(&self, q: &Query<'_>, listing: &Listing, dates: &mut [Date]) -> Result<(), Error> {
        for (version, at) in self.store.published(q.source(), q.package)? {
            if let Some(i) = listing.releases.iter().position(|r| r.version == version) {
                dates[i] = Date::At(at);
            }
        }
        let mut order: Vec<usize> = (0..dates.len()).collect();
        order.sort_by(|a, b| q.eco.compare(&listing.releases[*b].version, &listing.releases[*a].version));
        order.truncate(PROBES - 4);
        order.extend(dates.len().saturating_sub(4)..dates.len());
        order.sort_unstable();
        order.dedup();
        let mut tasks = tokio::task::JoinSet::new();
        for i in order.into_iter().filter(|i| dates[*i] == Date::Unknown) {
            if let Some(path) = q.eco.probe_path(q.path, q.package, &listing.releases[i].version) {
                let (upstream, host, mirror) = (self.upstream.clone(), q.host.to_owned(), self.mirror(q.eco, q.host, &path));
                tasks.spawn(async move {
                    match mirror {
                        Some(t) => (i, mirrored(&upstream, &t).await, Some((host, path))),
                        None => (i, last_modified(&upstream, &host, &path).await, None),
                    }
                });
            }
        }
        let mut found = Vec::new();
        while let Some(done) = tasks.join_next().await {
            let (i, mut at, public) = done?;
            if let Some((host, path)) = public
                && self.waits(q, listing, i, at.map_or(Date::Unknown, Date::At))
            {
                at = last_modified(&self.upstream, &host, &path).await.or(at);
            }
            if let Some(at) = at {
                dates[i] = Date::At(at);
                found.push((listing.releases[i].version.clone(), at));
            }
        }
        if !found.is_empty() {
            self.store.remember_published(q.source(), q.package, found);
        }
        // Not looked up means not seen as new. The download itself is checked with its real date.
        dates.iter_mut().filter(|d| **d == Date::Unknown).for_each(|d| *d = Date::Before(0));
        Ok(())
    }

    async fn artifact(self: &Arc<Self>, eco: &'static dyn Ecosystem, host: &'static str, path: &str, item: Item, origin: &Arc<dyn Origin>, mut request: Request<Incoming>) -> Result<Response<Body>, Error> {
        let headers = request.headers_mut();
        let auth = headers.get(AUTHORIZATION).cloned();
        let (partial, whole) = (headers.contains_key(header::RANGE), request.method() == Method::GET);
        // A compressed transfer would not match the checksum.
        request.headers_mut().insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        // Asking for the file and checking it at the same time costs only the slower of the two.
        let probe = eco.dates() == Dates::Probe;
        let target = match self.mirrored_file(eco, host, path, &item).await? {
            Some(None) => return Ok(message(StatusCode::NOT_FOUND, "The mirror does not have this file.")),
            t => t.flatten(),
        };
        let (response, checked) = if probe {
            let response = self.forward(target, host, path, request).await?;
            if !response.status().is_success() && !response.status().is_redirection() {
                return Ok(response.map(Body::Stream));
            }
            let checked = self.check_by_probe(eco, host, path, &item, response.headers()).await?;
            (response, Ok(checked))
        } else {
            let (response, checked) = tokio::join!(self.forward(target, host, path, request), self.check(eco, &item, auth.as_ref()));
            let response = response?;
            if response.status() == StatusCode::NOT_FOUND || response.status() == StatusCode::NOT_MODIFIED {
                return Ok(response.map(Body::Stream));
            }
            (response, checked?)
        };
        let (project, tool) = origin.resolve();
        let mut event = Event { at: now(), eco: eco.id(), package: item.package.clone(), version: item.version.clone(), project, tool, ..Default::default() };
        let verdict = match &checked {
            Err(reason) => Verdict::Block(reason.clone()),
            Ok(c) => {
                let advisories = self.store.advisories(eco, &item.package)?;
                self.store.policy().evaluate(eco, &item.package, &item.version, c.date, &advisories, now())
            }
        };
        match verdict {
            Verdict::Block(reason) => {
                event.result = reason.id();
                event.published = if let Reason::TooNew { published, .. } = &reason { Some(*published) } else { None };
                event.detail = match &reason {
                    Reason::Malware { advisory } | Reason::Vulnerable { advisory } => advisory.clone(),
                    Reason::TooNew { allowed_at, .. } => allowed_at.to_string(),
                    _ => String::new(),
                };
                guardian_log::info!(package = item.package, version = item.version, ecosystem = eco.id(), reason = event.result, detail = event.detail, project = event.project, tool = event.tool, "blocked");
                self.store.record(event);
                return Ok(refuse(&reason.explain(eco.name(), &item.package, &item.version, now())));
            }
            Verdict::Warn { advisory } => (event.result, event.detail) = ("warn", advisory),
            Verdict::Allow => event.result = "ok",
        }
        let expected = checked.ok().and_then(|c| c.digest);
        let counts = whole && eco.is_package(&item.file);
        if !counts || response.status().is_redirection() {
            if counts {
                self.store.record(event);
            }
            return Ok(response.map(Body::Stream));
        }
        // A part of a file has no checksum of its own. Clients that ask for parts check the listing's checksum themselves.
        let check = expected.filter(|_| !partial && response.status() == StatusCode::OK).and_then(|(a, d)| Some((digest::context(a)?, d)));
        let engine = self.clone();
        let done = move |ok: bool| {
            guardian_log::debug!(package = event.package, version = event.version, ecosystem = event.eco, project = event.project, ok, "downloaded");
            if !ok {
                guardian_log::warn!(package = event.package, version = event.version, ecosystem = event.eco, "the checksum is wrong");
                (event.result, event.detail) = (Reason::BadSignature.id(), "checksum".into());
            }
            engine.store.record(event);
        };
        Ok(response.map(|inner| Body::Checked(Box::new(CheckedBody { inner, digest: check, held: None, done: Some(Box::new(done)) }))))
    }

    /// Date and checksum of a file, from the database or the listing.
    async fn check(&self, eco: &'static dyn Ecosystem, item: &Item, auth: Option<&HeaderValue>) -> Result<Result<Checked, Reason>, Error> {
        let policy = self.store.policy();
        if let Some(c) = self.store.checked(eco.id(), &item.package, &item.file)? {
            // An upper limit from back then can be too vague after the wait was made longer.
            if !matches!(c.date, Date::Before(t) if t > now() - policy.min_age) {
                return Ok(Ok(c));
            }
        }
        let Some((host, path)) = eco.listing_url(&item.package) else { return Ok(Err(Reason::UnknownDate)) };
        // The same form that installs ask for, so it is usually there already.
        let accept = eco.listing_accept("application/vnd.npm.install-v1+json");
        let query = self.query(eco, host, &path, &item.package, accept, auth);
        let served = match self.served(&query).await? {
            Outcome::Served(s) => s,
            Outcome::Answer(..) => return Ok(Err(Reason::UnknownDate)),
        };
        let base = item.file.strip_suffix(".metadata").unwrap_or(&item.file);
        if let Some(reason) = served.blocked.get(base).or_else(|| served.blocked.get(&item.version)) {
            return Ok(Err(reason.clone()));
        }
        let proof = tokio::task::block_in_place(|| eco.proof(&served.body, &item.version, &item.file));
        let date = match &served.dates {
            // Only a file that the listing knows can have this date.
            Known::All(d) if proof.is_some() || base != item.file && eco.proof(&served.body, &item.version, base).is_some() => Some(*d),
            Known::All(_) => None,
            Known::Each(dates) => dates.get(base).or_else(|| dates.get(&item.version)).copied(),
        };
        let Some(date) = date else { return Ok(Err(Reason::UnknownDate)) };
        let exact = if let Date::At(t) = date { Some(t) } else { None };
        if proof.as_ref().and_then(|p| p.signature.as_ref()).is_some_and(|s| !digest::signed(eco, s, exact)) {
            return Ok(Err(Reason::BadSignature));
        }
        let checked = Checked { version: item.version.clone(), date, digest: proof.map(|p| (p.algorithm, p.digest)) };
        self.store.remember_checked(eco.id(), &item.package, &item.file, checked.clone());
        Ok(Ok(checked))
    }

    /// The date of a version from the file that is published with it.
    async fn check_by_probe(&self, eco: &'static dyn Ecosystem, host: &str, path: &str, item: &Item, headers: &HeaderMap) -> Result<Checked, Error> {
        let result = |date| Checked { version: item.version.clone(), date, digest: None };
        let mirror = self.mirror(eco, host, path);
        let source = mirror.as_ref().map_or(host, Target::source);
        if let Some(at) = self.store.published_at(source, &item.package, &item.version)? {
            return Ok(result(Date::At(at)));
        }
        let probe = eco.probe_path(path, &item.package, &item.version);
        let own = http_date(headers);
        let at = if mirror.is_some() {
            // The file next to it, in the same place on the mirror.
            let at = match &probe {
                Some(p) if p != path => match self.mirror(eco, host, p) {
                    Some(t) => mirrored(&self.upstream, &t).await.or(own),
                    None => own,
                },
                _ => own,
            };
            let date = at.map_or(Date::Unknown, Date::At);
            let waits = matches!(self.store.policy().evaluate(eco, &item.package, &item.version, date, &[], now()), Verdict::Block(_));
            match &probe {
                Some(p) if waits => last_modified(&self.upstream, host, p).await.or(at),
                _ => at,
            }
        } else {
            match probe {
            // The file itself is the one that tells.
            Some(p) if p == path && own.is_some() => own,
            Some(p) => last_modified(&self.upstream, host, &p).await.or(own),
            None => own,
            }
        };
        let Some(at) = at else { return Ok(result(Date::Unknown)) };
        self.store.remember_published(source, &item.package, vec![(item.version.clone(), at)]);
        Ok(result(Date::At(at)))
    }
}

struct Item {
    package: String,
    version: String,
    file: String,
}

impl Served {
    fn weight(&self) -> usize {
        // Measured: a version takes about 120 bytes.
        self.body.len() + if let Known::Each(d) = &self.dates { d.len() * 120 } else { 0 }
    }
}

const AGENT: &str = concat!("guardian-shield/", env!("CARGO_PKG_VERSION"));

/// The dates, unless some have to be looked up elsewhere.
fn own_dates(listing: &Listing, cutoff: i64) -> Option<Vec<Date>> {
    // When nothing changed since before the cutoff, every version is old enough. This is the usual case.
    let all = listing.last_change.filter(|t| *t <= cutoff).map(Date::Before);
    listing.releases.iter().map(|r| r.published.map(Date::At).or(all)).collect()
}

fn unpack(l: &Stored) -> Result<Bytes, Error> {
    if !l.gzip {
        return Ok(l.body.clone().into());
    }
    let mut out = Vec::with_capacity(l.body.len() * 6);
    GzDecoder::new(&l.body[..]).take(MAX_LISTING as u64 + 1).read_to_end(&mut out)?;
    if out.len() > MAX_LISTING { Err("the listing is too large".into()) } else { Ok(out.into()) }
}

/// Seconds until we ask the registry again: what it says, within reason.
fn freshness(h: &HeaderMap) -> i64 {
    let control = h.get(header::CACHE_CONTROL).and_then(|c| c.to_str().ok()).unwrap_or_default();
    let age = control.split(',').find_map(|p| p.trim().strip_prefix("max-age=")?.parse::<i64>().ok());
    age.unwrap_or(60).clamp(10, 3600)
}

fn http_date(h: &HeaderMap) -> Option<i64> {
    let text = h.get(header::LAST_MODIFIED)?.to_str().ok()?;
    // The Gradle portal writes `Thu, 8 Aug`, where the standard says `Thu, 08 Aug`.
    let padded = text.split_once(", ").filter(|(_, d)| d.as_bytes().get(1) == Some(&b' ')).map(|(day, date)| format!("{day}, 0{date}"));
    let t = httpdate::parse_http_date(padded.as_deref().unwrap_or(text)).ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// The date of a small file. Follows redirects, since some repositories keep files elsewhere.
async fn last_modified(upstream: &Upstream, host: &str, path: &str) -> Option<i64> {
    let mut url = format!("https://{host}{path}");
    for _ in 0..4 {
        let r = upstream.send(Request::head(&url).header(header::USER_AGENT, AGENT).body(Body::Empty).ok()?).await.ok()?;
        if r.status().is_redirection() {
            if let Some(t) = http_date(r.headers()) {
                return Some(t);
            }
            url = r.headers().get(header::LOCATION)?.to_str().ok()?.to_owned();
            continue;
        }
        return r.status().is_success().then(|| http_date(r.headers()))?;
    }
    None
}

async fn mirrored(upstream: &Upstream, target: &Target) -> Option<i64> {
    let r = target.send(upstream, &Method::HEAD, &HeaderMap::new()).await.ok()?;
    r.status().is_success().then(|| http_date(r.headers()))?
}

async fn answer(r: Response<Incoming>) -> Result<Fetched, Error> {
    let (mut parts, body) = r.into_parts();
    strip(&mut parts.headers);
    Ok(Fetched::Answer(parts.status, parts.headers, Limited::new(body, 1 << 20).collect().await?.to_bytes()))
}

/// Removes headers that belong to one connection only.
fn strip(h: &mut HeaderMap) {
    let named: Vec<HeaderName> = h.get_all(header::CONNECTION).iter().filter_map(|c| c.to_str().ok()).flat_map(|c| c.split(',')).filter_map(|n| n.trim().parse().ok()).collect();
    for n in named.iter().chain(&[header::CONNECTION, header::TRANSFER_ENCODING, header::UPGRADE, header::TE, header::HOST, header::PROXY_AUTHORIZATION]) {
        h.remove(n);
    }
    h.remove("keep-alive");
    h.remove("proxy-connection");
}

fn content_type(accept: &'static str, path: &str) -> &'static str {
    match accept {
        "*/*" if path.ends_with(".xml") => "text/xml",
        "*/*" => "text/plain",
        a => a,
    }
}

fn refuse(text: &str) -> Response<Body> {
    message(StatusCode::FORBIDDEN, text)
}

/// The text goes everywhere tools look: the status line (Gradle), a JSON field (npm) and the body (Cargo).
fn message(status: StatusCode, text: &str) -> Response<Body> {
    let mut r = Response::new(Bytes::from(serde_json::json!({ "error": text }).to_string()).into());
    *r.status_mut() = status;
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(reason) = ReasonPhrase::try_from(text.as_bytes().to_vec()) {
        r.extensions_mut().insert(reason);
    }
    r
}

/// An error with everything that caused it.
fn chain(e: &dyn std::error::Error) -> String {
    let (mut text, mut next) = (e.to_string(), e.source());
    while let Some(e) = next {
        text = format!("{text}: {e}");
        next = e.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_with_and_without_a_leading_zero() {
        for (text, at) in [("Thu, 08 Aug 2024 05:44:24 GMT", Some(1_723_095_864)), ("Thu, 8 Aug 2024 05:44:24 GMT", Some(1_723_095_864)), ("yesterday", None), ("", None)] {
            let h = HeaderMap::from_iter([(header::LAST_MODIFIED, HeaderValue::from_static(text))]);
            assert_eq!(http_date(&h), at, "{text}");
        }
    }
}

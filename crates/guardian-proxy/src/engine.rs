//! Answers registry requests. Three kinds matter:
//! - A listing: fetched once, stored, and rewritten without the versions the policy blocks.
//! - A package file: checked, then streamed while its checksum is verified.
//! - Anything else: passed on unchanged.
//!
//! Everything found out is kept: listings with their ETag, dates and checksums for good. A package that was checked
//! before needs no request but its own.

use crate::{
    Authority, Error, Upstream,
    body::{Body, Checked as CheckedBody, Failure, Seal, Sum},
    digest,
    hold::{self, Waits},
    mirror::{Mirror, Target},
    now,
    signers::{Found, Reading, Signed, Signers},
    site::Site,
};
use bytes::Bytes;
use flate2::read::GzDecoder;
use guardian_core::{
    Date, Policy, Reason, Store, Verdict,
    hold::{MINUTES, holds},
    policy::Rules,
    store::{ASKING, Checked, Event, HELD, Listing as Stored},
};
use guardian_registry::{Algorithm, Dates, Listing, Request as Kind, Signature};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode,
    header::{self, AUTHORIZATION},
};
use http_body_util::{BodyExt, Limited};
use hyper::{body::Incoming, ext::ReasonPhrase};
use std::{
    borrow::Cow,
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
/// State: the keys of every certificate this Mac made for a server, separated by spaces.
const OWN_KEYS: &str = "own_keys";
/// Seconds without a request until memory is given back.
const IDLE: i64 = 20;
/// Publish dates to look up at once, and in total, for a repository without dates in its listing.
const PROBES: usize = 12;

/// Who sent a request. Asked only when a package is downloaded, and at that moment, since one connection of a build
/// daemon can serve several projects.
pub trait Origin: Send + Sync {
    /// Project folder and tool, empty when not known.
    fn resolve(&self) -> (String, String);
    /// The user whose program this is, if known. May take a moment.
    fn user(&self) -> Option<u32> {
        None
    }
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
    pub(crate) upstream: Upstream,
    ready: Mutex<Ready>,
    flights: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    unpacking: Semaphore,
    pub(crate) signers: Signers,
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
    site: &'a Site,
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
            return match self.site.is_own().then(|| self.site.eco.uniform(&body)) {
                Some(Some(Cow::Owned(b))) => Ok(b.into()),
                Some(None) => Err("the listing cannot be read".into()),
                _ => Ok(body),
            };
        }
        Ok(self.site.eco.localize(&body).ok_or("the listing cannot be read")?.into_owned().into())
    }
    /// Where looked up dates belong to.
    fn source(&self) -> &str {
        self.mirror.as_ref().map_or(self.site.source(), Target::source)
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

/// The project and the tool behind a download. What is installed for the whole Mac belongs to that place instead.
fn asked_by(eco: &dyn guardian_registry::Ecosystem, origin: &dyn Origin) -> (String, String) {
    let (project, tool) = origin.resolve();
    (guardian_registry::place(eco).map_or(project, str::to_owned), tool)
}

fn guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn new(store: Arc<Store>, upstream: Upstream) -> Arc<Self> {
        // Also those of certificates that were replaced since. macOS may still trust them.
        match store.state(OWN_KEYS) {
            Ok(kept) => drop(upstream.refuse(kept.iter().flat_map(|k| k.split_whitespace()).map(str::to_owned))),
            Err(e) => guardian_log::warn!("the keys of earlier certificates could not be read: {e}"),
        }
        Arc::new(Self {
            store,
            upstream,
            ready: Mutex::default(),
            flights: Mutex::default(),
            unpacking: Semaphore::new(UNPACKED as usize),
            signers: Signers::default(),
            active: AtomicI64::new(0),
            mirrors: RwLock::default(),
        })
    }

    /// Accepts no server from outside that uses a key of these certificates, also after a restart.
    pub(crate) fn refuse(&self, own: &Authority) {
        if let Some(all) = self.upstream.refuse(own.keys.iter().cloned())
            && let Err(e) = self.store.set_state(OWN_KEYS, &all.join(" "))
        {
            guardian_log::warn!("the keys of the certificates could not be kept: {e}");
        }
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

    fn mirror(&self, site: &Site, host: &str, path: &str) -> Option<Target> {
        let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host)?.clone();
        Some(Target::new(mirror, &site.eco.mirror_path(host, path)?))
    }

    /// Where a mirror has a file. The outer `None` means there is no mirror, the inner one that it does not have it.
    async fn mirrored_file(&self, site: &Site, path: &str, item: &Item) -> Result<Option<Option<Target>>, Error> {
        let (eco, host) = (site.eco, &*site.host);
        if let Some(t) = self.mirror(site, host, path) {
            return Ok(Some(Some(t)));
        }
        let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host).cloned();
        let (Some(mirror), Some(index)) = (mirror, eco.mirror_index(&item.package)) else { return Ok(None) };
        let index = Target::new(mirror, &index);
        let query =
            Query { site, host, path, package: &item.package, accept: eco.listing_accept(""), auth: None, mirror: Some(index.clone()) };
        let Fetched::Listing(l) = self.fetch(&query.key(), &query, None).await? else { return Ok(Some(None)) };
        let link = tokio::task::block_in_place(|| Ok::<_, Error>(eco.mirror_file(&unpack(&l)?, &item.version, &item.file)))?;
        Ok(Some(link.map(|l| index.link(&l)).transpose()?))
    }

    fn query<'a>(
        &self,
        site: &'a Site,
        host: &'a str,
        path: &'a str,
        package: &'a str,
        accept: &'static str,
        auth: Option<&'a HeaderValue>,
    ) -> Query<'a> {
        let mirror = self.mirror(site, host, path);
        Query { site, host, path, package, accept, auth: auth.filter(|_| mirror.is_none()), mirror }
    }

    /// Gives memory back once nothing was asked for a while. The database still has every listing.
    pub async fn trim(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(IDLE as u64)).await;
            let last = self.active.load(Ordering::Relaxed);
            if last != 0 && now() - last >= IDLE && self.active.compare_exchange(last, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                *guard(&self.ready) = Ready::default();
                self.signers.clear();
                crate::allocator::release();
            }
        }
    }

    /// Never fails: every problem becomes an answer that says what is wrong.
    pub async fn handle(self: &Arc<Self>, site: &Site, origin: &Arc<dyn Origin>, request: Request<Incoming>) -> Response<Body> {
        self.active.store(now(), Ordering::Relaxed);
        let (eco, host) = (site.eco, &*site.host);
        let path = request.uri().path_and_query().map_or("/", |p| p.as_str()).to_owned();
        if path == HEALTH {
            return Response::new(Bytes::from_static(HEALTHY.as_bytes()).into());
        }
        let path = site.usual_path(&path).unwrap_or(path);
        let read = matches!(*request.method(), Method::GET | Method::HEAD);
        let kind = match read {
            _ if site.refuses(&path) => Kind::Unrecognized,
            true => site.classify(&path),
            false => Kind::Other,
        };
        let result = match kind {
            Kind::Listing { package, checksum } => self.listing(site, &path, &package, checksum, request.headers(), origin).await,
            Kind::Artifact { package, version, file } => self.download(site, &path, Item { package, version, file }, origin, request).await,
            Kind::Contents { package } => self.contents(site, &path, &package, request).await,
            Kind::Other if let Some(text) = site.constant(&path) => {
                let moved = site.relink(text.as_bytes()).map(Bytes::from);
                Ok(Response::new(moved.unwrap_or_else(|| Bytes::from_static(text.as_bytes())).into()))
            }
            Kind::Other => {
                let target = self.mirror(site, host, &path);
                self.forward(target, host, &path, request.map(Body::Stream)).await.map(|r| r.map(Body::Stream))
            }
            Kind::Unrecognized => Ok(refuse(&Reason::Unrecognized.explain(eco.name(), "", "", now()))),
        };
        let result = result.and_then(|response| {
            // After one of these two, some tools ask elsewhere.
            let missing = read && matches!(response.status(), StatusCode::NOT_FOUND | StatusCode::GONE);
            Ok(match missing.then(|| self.refuse_missing(site, &path, origin)).transpose()? {
                Some(Some(refusal)) => refusal,
                _ => response,
            })
        });
        result.unwrap_or_else(|e| {
            guardian_log::warn!(host, ecosystem = eco.id(), "a request failed: {}", chain(&*e));
            let mirror = self.mirrors.read().unwrap_or_else(|e| e.into_inner()).get(host).filter(|_| read).cloned();
            let place = mirror.map_or_else(|| host.to_owned(), |m| format!("{}, the mirror for {host}", m.host()));
            message(StatusCode::BAD_GATEWAY, &format!("Guardian Shield could not use {place}: {}", chain(&*e)))
        })
    }

    /// What the registry does not have, such as malware that it took down, can still be at its source. Known malware and
    /// what is never allowed is therefore refused, not reported as missing.
    fn refuse_missing(&self, site: &Site, path: &str, origin: &Arc<dyn Origin>) -> Result<Option<Response<Body>>, Error> {
        let eco = site.eco;
        let Some((package, version)) = eco.sought(path) else { return Ok(None) };
        let advisories = self.store.advisories(eco, &package)?;
        let policy = self.policy(site);
        // Old enough for any wait, since nobody can tell its age.
        let date = Date::Before(0);
        let verdict = match &version {
            Some(v) => policy.evaluate(eco, &package, v, date, &advisories, now()),
            // No version is named, so one report of malware stands for the package.
            None => match advisories.iter().find(|a| a.malware) {
                Some(a) if !policy.off => Verdict::Block(Reason::Malware { advisory: a.id.clone() }),
                _ => policy.evaluate(eco, &package, "", date, &[], now()),
            },
        };
        let Verdict::Block(reason) = verdict else { return Ok(None) };
        let version = version.unwrap_or_default();
        let (project, tool) = asked_by(eco, origin.as_ref());
        let detail = match &reason {
            Reason::Malware { advisory } | Reason::Vulnerable { advisory } => advisory.clone(),
            _ => String::new(),
        };
        let text = reason.explain(eco.name(), &package, &version, now());
        guardian_log::info!(package, version, ecosystem = eco.id(), reason = reason.id(), detail, project, tool, "blocked");
        self.store.record(Event {
            at: now(),
            eco: eco.id(),
            package,
            version,
            project,
            tool,
            result: reason.id(),
            detail,
            ..Default::default()
        });
        Ok(Some(refuse(&text)))
    }

    /// Hands on a document and notes what it says about files that are asked for later.
    async fn contents(&self, site: &Site, path: &str, package: &str, mut request: Request<Incoming>) -> Result<Response<Body>, Error> {
        let whole = request.method() == Method::GET;
        request.headers_mut().insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        // Otherwise the answer could be a part, or that nothing changed.
        for h in [header::RANGE, header::IF_NONE_MATCH, header::IF_MODIFIED_SINCE] {
            request.headers_mut().remove(h);
        }
        let response = self.forward(self.mirror(site, &site.host, path), &site.host, path, request.map(Body::Stream)).await?;
        if !whole || response.status() != StatusCode::OK {
            return Ok(response.map(Body::Stream));
        }
        let (parts, body) = response.into_parts();
        let body = Limited::new(body, MAX_LISTING).collect().await?.to_bytes();
        tokio::task::block_in_place(|| {
            for c in site.eco.contents(&body) {
                let digest = site.eco.named_by_checksum(&c.file).map(|p| (p.algorithm, p.digest));
                self.store.remember_checked(
                    site.files(),
                    package,
                    &c.file,
                    Checked { version: c.version, date: Date::At(c.published), digest, signed: false },
                );
            }
            // The files are asked for right after this.
            self.store.flush();
        });
        Ok(Response::from_parts(parts, body.into()))
    }

    /// Hands on a request that has nothing to do with packages, for servers that have more than those.
    pub async fn pass(&self, host: &str, request: Request<Incoming>) -> Response<Body> {
        let path = request.uri().path_and_query().map_or("/", |p| p.as_str()).to_owned();
        match self.forward(None, host, &path, request.map(Body::Stream)).await {
            Ok(r) => r.map(Body::Stream),
            Err(e) => message(StatusCode::BAD_GATEWAY, &format!("Guardian Shield could not use {host}: {}", chain(&*e))),
        }
    }

    async fn forward(&self, mirror: Option<Target>, host: &str, path: &str, request: Request<Body>) -> Result<Response<Incoming>, Error> {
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
        let mut out = Request::builder().method(parts.method).uri(format!("https://{host}{path}")).body(body)?;
        *out.headers_mut() = parts.headers;
        strip(out.headers_mut());
        let mut response = self.upstream.send(out).await?;
        strip(response.headers_mut());
        *response.version_mut() = http::Version::default();
        Ok(response)
    }

    #[allow(clippy::too_many_arguments)]
    async fn listing(
        &self,
        site: &Site,
        path: &str,
        package: &str,
        checksum: Option<Algorithm>,
        headers: &HeaderMap,
        origin: &Arc<dyn Origin>,
    ) -> Result<Response<Body>, Error> {
        let eco = site.eco;
        let client_accept = headers.get(header::ACCEPT).and_then(|a| a.to_str().ok()).unwrap_or("*/*");
        let path = if checksum.is_some() { path.rsplit_once('.').map_or(path, |p| p.0) } else { path };
        let query = self.query(site, &site.host, path, package, eco.listing_accept(client_accept), headers.get(AUTHORIZATION));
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
            let (project, tool) = asked_by(eco, origin.as_ref());
            self.store.record(Event {
                at: now(),
                eco: eco.id(),
                package: package.into(),
                version: version.clone(),
                result: HELD,
                project,
                tool,
                published: Some(*published),
                ..Default::default()
            });
        }
        if let Some(a) = checksum {
            // The registry's checksum is for the unchanged listing. MD5 is optional, clients try another one.
            return Ok(digest::hex(a, &served.body)
                .map_or_else(|| message(StatusCode::NOT_FOUND, "not available"), |h| Response::new(Bytes::from(h).into())));
        }
        // What is kept has the public links. At our own server they are moved on the way out, and tools, which keep
        // listings, must not take one with other links for the same.
        let etag = match site.address() {
            Some(at) => {
                let both = [served.etag.as_bytes(), at.as_bytes()].concat();
                HeaderValue::try_from(format!("\"{}\"", digest::hex(Algorithm::Sha256, &both).ok_or("no checksum")?))?
            }
            None => served.etag.clone(),
        };
        let mut response = Response::new(Body::Empty);
        let h = response.headers_mut();
        // Clients ask every time, which costs no network here, so an approval works on the next run.
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        h.insert(header::VARY, HeaderValue::from_static("accept"));
        h.insert(header::ETAG, etag.clone());
        if headers.get(header::IF_NONE_MATCH).is_some_and(|c| *c == etag) {
            *response.status_mut() = StatusCode::NOT_MODIFIED;
            return Ok(response);
        }
        let listing = tokio::task::block_in_place(|| site.relink(&served.body)).map_or_else(|| served.body.clone(), Bytes::from);
        let (body, kind) = match eco.present(&listing, client_accept) {
            Some((body, kind)) => (body.into(), kind),
            None => (listing, content_type(query.accept, path)),
        };
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        *response.body_mut() = body.into();
        Ok(response)
    }

    /// The rewritten listing, from memory if possible. Requests for the same listing wait for one fetch.
    async fn served(&self, q: &Query<'_>) -> Result<Outcome, Error> {
        // What a login opens is kept only for the same login.
        let login = q.auth.filter(|_| q.site.is_own()).and_then(|a| digest::hex(Algorithm::Sha256, a.as_bytes()));
        let key = login.as_ref().map_or_else(|| q.key(), |l| format!("{}|{l}", q.key()));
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
        let mut private = login.is_some();
        let mut fetched = self.fetch(&key, q, q.auth.filter(|_| private)).await?;
        if !private
            && q.auth.is_some()
            && matches!(fetched, Fetched::Answer(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND, ..))
        {
            private = true;
            fetched = self.fetch(&key, q, q.auth).await?;
        }
        let stored = match fetched {
            Fetched::Listing(l) => l,
            Fetched::Answer(s, h, b) => return Ok(Outcome::Answer(s, h, b)),
        };
        let served = Arc::new(self.decide(q, stored).await?);
        if !private || login.is_some() {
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
        let mut request =
            Request::get(format!("https://{}{}", q.host, q.path)).header(header::ACCEPT, q.accept).header(header::ACCEPT_ENCODING, "gzip");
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
            let listing = q.site.eco.parse(&body).ok_or("the listing cannot be read")?;
            Ok((body, listing))
        })?;
        if let Some(dates) = own_dates(&listing, cutoff)
            && (q.mirror.is_none() || !self.any_waits(q, &listing, &dates))
        {
            return tokio::task::block_in_place(|| self.apply(q, stored.fresh_until, body, listing, dates));
        }
        drop((body, turn));
        let mut dates = self.dates(q, &listing).await?;
        if q.mirror.is_some() && q.site.eco.dates() != Dates::Probe {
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
        let (now, epoch, policy) = (now(), self.store.epoch(), self.policy(q.site));
        let advisories = self.store.advisories(q.site.eco, q.package)?;
        // What decides for this package is found once, not once for each of its versions.
        let rules = policy.rules(q.site.eco, q.package, &advisories);
        let (mut blocked, mut valid_until) = (HashMap::new(), policy.next_expiry(now).unwrap_or(i64::MAX));
        let hidden: Vec<bool> = listing
            .releases
            .iter()
            .zip(&dates)
            .map(|(r, date)| {
                let Verdict::Block(reason) = rules.evaluate(&r.version, *date, now) else {
                    return false;
                };
                if let Reason::TooNew { allowed_at, .. } = reason {
                    valid_until = valid_until.min(allowed_at);
                }
                blocked.insert(r.file.clone().unwrap_or_else(|| r.version.clone()), reason);
                true
            })
            .collect();
        let newest = |hide: bool| {
            let listed =
                listing.releases.iter().zip(&hidden).zip(&dates).filter(|((r, h), _)| **h == hide && !q.site.eco.is_preview(&r.version));
            listed.map(|((r, _), d)| (&r.version, *d)).max_by(|a, b| q.site.eco.compare(a.0, b.0))
        };
        let held = match newest(true).filter(|_| !blocked.is_empty()) {
            Some((v, Date::At(t)))
                if t > now - policy.min_age && newest(false).is_none_or(|(old, _)| q.site.eco.compare(v, old).is_gt()) =>
            {
                Some((v.clone(), t))
            }
            _ => None,
        };
        let body = if blocked.is_empty() { body } else { q.site.eco.hide(&body, &hidden).ok_or("the listing cannot be read")?.into() };
        let etag = q.site.eco.etag(&body).or_else(|| digest::hex(Algorithm::Sha1, &body)).unwrap_or_default();
        let dates = match dates.first() {
            Some(first) if dates.iter().all(|d| d == first) => Known::All(*first),
            _ => Known::Each(listing.releases.into_iter().zip(dates).map(|(r, d)| (r.file.unwrap_or(r.version), d)).collect()),
        };
        Ok(Served { body, etag: HeaderValue::from_str(&format!("\"{etag}\""))?, blocked, dates, epoch, fresh_until, valid_until, held })
    }

    /// The rules as they are for one place.
    fn policy(&self, site: &Site) -> Arc<Policy> {
        let policy = self.store.policy();
        if site.waits() { policy } else { Arc::new(Policy { min_age: 0, ..(*policy).clone() }) }
    }

    /// Whether a version is held back only because of its date.
    fn waits(&self, q: &Query<'_>, version: &str, date: Date) -> bool {
        let policy = self.store.policy();
        Self::held_by_date(q, &policy.rules(q.site.eco, q.package, &[]), version, date)
    }

    fn held_by_date(q: &Query<'_>, rules: &Rules<'_>, version: &str, date: Date) -> bool {
        q.site.waits() && matches!(rules.evaluate(version, date, now()), Verdict::Block(_))
    }

    /// Whether any of the releases is held back only because of its date.
    fn any_waits(&self, q: &Query<'_>, listing: &Listing, dates: &[Date]) -> bool {
        let policy = self.store.policy();
        let rules = policy.rules(q.site.eco, q.package, &[]);
        listing.releases.iter().zip(dates).any(|(r, d)| Self::held_by_date(q, &rules, &r.version, *d))
    }

    /// Mirrors can report when they copied a package, which is later than its release. So the public registry is asked,
    /// but only if that decides something: names of trusted internal packages stay inside the company.
    async fn correct(&self, q: &Query<'_>, listing: &Listing, dates: &mut [Date]) {
        let policy = self.store.policy();
        let rules = policy.rules(q.site.eco, q.package, &[]);
        let waiting: Vec<usize> =
            (0..dates.len()).filter(|i| Self::held_by_date(q, &rules, &listing.releases[*i].version, dates[*i])).collect();
        if waiting.is_empty() {
            return;
        }
        let accept = if let Dates::Larger(a) = q.site.eco.dates() { a } else { q.accept };
        let public = Query { accept, mirror: None, auth: None, ..*q };
        let Ok(Fetched::Listing(l)) = self.fetch(&public.key(), &public, None).await else { return };
        let Ok(_turn) = self.room(&l).await else { return };
        let full = tokio::task::block_in_place(|| q.site.eco.parse(&unpack(&l).ok()?));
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
        match q.site.eco.dates() {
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
                        let full = q.site.eco.parse(&larger.read(&l)?).ok_or("the listing cannot be read")?;
                        let known: HashMap<&str, i64> =
                            full.releases.iter().filter_map(|r| Some((r.version.as_str(), r.published?))).collect();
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
        if q.site.is_own() {
            later(&mut dates);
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
        order.sort_by(|a, b| q.site.eco.compare(&listing.releases[*b].version, &listing.releases[*a].version));
        order.truncate(PROBES - 4);
        order.extend(dates.len().saturating_sub(4)..dates.len());
        order.sort_unstable();
        order.dedup();
        let mut tasks = tokio::task::JoinSet::new();
        for i in order.into_iter().filter(|i| dates[*i] == Date::Unknown) {
            if let Some(path) = q.site.probe_path(q.path, q.package, &listing.releases[i].version) {
                let (upstream, host, mirror) = (self.upstream.clone(), q.host.to_owned(), self.mirror(q.site, q.host, &path));
                let auth = q.auth.filter(|_| q.site.is_own()).cloned();
                tasks.spawn(async move {
                    match mirror {
                        Some(t) => (i, mirrored(&upstream, &t).await, Some((host, path))),
                        None => (i, last_modified(&upstream, &host, &path, auth.as_ref()).await, None),
                    }
                });
            }
        }
        let mut found = Vec::new();
        while let Some(done) = tasks.join_next().await {
            let (i, mut at, public) = done?;
            if let Some((host, path)) = public
                && self.waits(q, &listing.releases[i].version, at.map_or(Date::Unknown, Date::At))
            {
                at = last_modified(&self.upstream, &host, &path, None).await.or(at);
            }
            if let Some(at) = at {
                dates[i] = Date::At(at);
                found.push((listing.releases[i].version.clone(), at));
            }
        }
        if !found.is_empty() {
            self.store.remember_published(q.source(), q.package, found);
        }
        later(dates);
        Ok(())
    }

    /// A download of a package file. One that a person could allow may wait for them first.
    async fn download(
        self: &Arc<Self>,
        site: &Site,
        path: &str,
        item: Item,
        origin: &Arc<dyn Origin>,
        request: Request<Incoming>,
    ) -> Result<Response<Body>, Error> {
        // Only reading comes here, so there is nothing in it besides its head.
        let head = request.into_parts().0;
        let again = |head| Request::from_parts(head, Body::Empty);
        let mut response = self.artifact(site, path, item.clone(), origin, again(head.clone()), true).await?;
        let Some(waits) = response.extensions_mut().remove::<Arc<Waits>>() else { return Ok(response) };
        hold::wait(&self.store, site.eco, &item.package, &waits).await;
        drop(waits);
        self.artifact(site, path, item, origin, again(head), false).await
    }

    /// Whether a refusal waits for a person: only if they can be told, and have not said to keep waiting.
    fn hold(&self, eco: &str, package: &str, version: &str, reason: &Reason) -> Option<Waits> {
        if !holds(reason) || self.store.kept_waiting(eco, package, version).unwrap_or(true) {
            return None;
        }
        let minutes = self.store.setting(MINUTES).ok().flatten()?;
        let hold = self.store.holds().begin(eco, package, version, minutes, now())?;
        Some(Waits { hold, version: version.into(), reason: reason.clone() })
    }

    async fn artifact(
        self: &Arc<Self>,
        site: &Site,
        path: &str,
        item: Item,
        origin: &Arc<dyn Origin>,
        mut request: Request<Body>,
        may_hold: bool,
    ) -> Result<Response<Body>, Error> {
        let (eco, host) = (site.eco, &*site.host);
        let headers = request.headers_mut();
        let auth = headers.get(AUTHORIZATION).cloned();
        // The same as the whole file, which can be checked.
        if headers.get(header::RANGE).is_some_and(|r| r == "bytes=0-") {
            headers.remove(header::RANGE);
        }
        // "It did not change" would be about a file that may be blocked by now.
        if request.method() == Method::GET {
            for name in [header::IF_MODIFIED_SINCE, header::IF_NONE_MATCH] {
                request.headers_mut().remove(name);
            }
        }
        let headers = request.headers();
        let (partial, whole) = (headers.contains_key(header::RANGE), request.method() == Method::GET);
        // A compressed transfer would not match the checksum.
        request.headers_mut().insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        // Repositories that a person added were chosen for their content, and rarely have signatures.
        let strict = whole && !site.is_own() && self.store.policy().looks_at_signatures(eco.id());
        let asc = if strict { eco.signature_path(path) } else { None };
        if asc.is_some() {
            // A part of a file cannot be checked.
            for name in [header::RANGE, header::IF_RANGE] {
                request.headers_mut().remove(name);
            }
        }
        let partial = partial && asc.is_none();
        // Asking for the file and checking it at the same time costs only the slower of the two.
        let probe = eco.dates() == Dates::Probe;
        let target = match self.mirrored_file(site, path, &item).await? {
            Some(None) => return Ok(message(StatusCode::NOT_FOUND, "The mirror does not have this file.")),
            t => t.flatten(),
        };
        let mut found = None;
        let (response, checked) = if probe {
            let response = self.forward(target, host, path, request).await?;
            if !response.status().is_success() && !response.status().is_redirection() {
                return Ok(response.map(Body::Stream));
            }
            let mut checked = self.check_by_probe(site, path, &item, response.headers(), auth.as_ref()).await?;
            let Some(asc) = &asc else {
                return self.hand_over(site, item, origin, response, Ok(checked), (None, None), whole, partial, may_hold).await;
            };
            // The place it was sent on to may be one that nobody checks.
            let response = self.follow(response).await?;
            if !response.status().is_success() {
                return Ok(response.map(Body::Stream));
            }
            match self.store.checked(site.files(), &item.package, &item.file)?.filter(|c| c.signed) {
                Some(known) => (checked.signed, checked.digest) = (true, known.digest),
                None => found = Some(self.signers.find(self, site, asc, &item.package).await),
            }
            (response, Ok(checked))
        } else {
            let (response, checked) = tokio::join!(self.forward(target, host, path, request), self.check(site, &item, auth.as_ref()));
            let response = response?;
            // Also when a login is missing: the tool has to hear that, and not that the date is unknown.
            if !response.status().is_success() && !response.status().is_redirection() || response.status() == StatusCode::NOT_MODIFIED {
                return Ok(response.map(Body::Stream));
            }
            let mut checked = checked?;
            // A listing without dates. What the server says about the file itself is the next best.
            if let Ok(c) = &mut checked
                && c.date == LATER
            {
                c.date = http_date(response.headers()).map_or(Date::Unknown, Date::At);
                if c.date != Date::Unknown {
                    self.store.remember_checked(site.files(), &item.package, &item.file, c.clone());
                }
            }
            (response, checked)
        };
        let found = match found.transpose() {
            Ok(f) => f,
            // Without the key servers nobody can tell. Whoever does not insist gets the file anyway.
            Err(e) if self.store.policy().needs_signature(eco.id(), &item.package, &item.version, now()) => return Err(e),
            Err(_) => None,
        };
        let doubt = match (&found, &checked) {
            (Some(f), _) => f.doubt(),
            // Signed by the registry, which the listing tells.
            (None, Ok(c)) if strict && !c.signed && (asc.is_some() || !eco.signing_keys().is_empty()) => Some(Reason::Unsigned),
            _ => None,
        };
        let signed = if let Some(Found::Signed(s)) = found { Some(s) } else { None };
        self.hand_over(site, item, origin, response, checked, (signed, doubt), whole, partial, may_hold).await
    }

    /// Follows redirects to the file itself.
    async fn follow(&self, mut response: Response<Incoming>) -> Result<Response<Incoming>, Error> {
        for _ in 0..4 {
            if !response.status().is_redirection() {
                break;
            }
            let to = response
                .headers()
                .get(header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .filter(|l| l.starts_with("https://"))
                .ok_or("the file was moved to a place that cannot be used")?;
            response = self.upstream.send(Request::get(to).header(header::USER_AGENT, AGENT).body(Body::Empty)?).await?;
            strip(response.headers_mut());
            *response.version_mut() = http::Version::default();
        }
        Ok(response)
    }

    /// A small file from anywhere, with redirects.
    pub(crate) async fn fetch_small(&self, url: &str) -> Result<(StatusCode, Bytes), Error> {
        let response =
            self.follow(self.upstream.send(Request::get(url).header(header::USER_AGENT, AGENT).body(Body::Empty)?).await?).await?;
        Ok((response.status(), Limited::new(response.into_body(), 4 << 20).collect().await?.to_bytes()))
    }

    /// A small file next to a package. `None` if there is none.
    pub(crate) async fn small(&self, site: &Site, path: &str) -> Result<Option<Bytes>, Error> {
        let (status, body) = match self.mirror(site, &site.host, path) {
            Some(t) => {
                let r = t.send(&self.upstream, &Method::GET, &HeaderMap::new()).await?;
                (r.status(), Limited::new(r.into_body(), 1 << 20).collect().await?.to_bytes())
            }
            None => self.fetch_small(&format!("https://{}{path}", site.host)).await?,
        };
        match status {
            StatusCode::OK => Ok(Some(body)),
            StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => Ok(None),
            _ => Err(format!("the signature could not be fetched ({status})").into()),
        }
    }

    /// Decides about a file, and streams it while the last checks go on.
    #[allow(clippy::too_many_arguments)]
    async fn hand_over(
        self: &Arc<Self>,
        site: &Site,
        mut item: Item,
        origin: &Arc<dyn Origin>,
        response: Response<Incoming>,
        checked: Result<Checked, Reason>,
        (signed, doubt): (Option<Box<Signed>>, Option<Reason>),
        whole: bool,
        partial: bool,
        may_hold: bool,
    ) -> Result<Response<Body>, Error> {
        let eco = site.eco;
        if let Ok(c) = &checked {
            // An address with only a checksum does not say it.
            item.version.clone_from(&c.version);
        }
        let (project, tool) = asked_by(eco, origin.as_ref());
        let mut event = Event {
            at: now(),
            eco: eco.id(),
            package: item.package.clone(),
            version: item.version.clone(),
            project,
            tool,
            ..Default::default()
        };
        let verdict = match &checked {
            Err(reason) => Verdict::Block(reason.clone()),
            Ok(c) => {
                let advisories = self.store.advisories(eco, &item.package)?;
                let policy = self.policy(site);
                match (policy.evaluate(eco, &item.package, &item.version, c.date, &advisories, now()), doubt) {
                    (v, Some(doubt)) if !v.is_block() && policy.needs_signature(eco.id(), &item.package, &item.version, now()) => {
                        Verdict::Block(doubt)
                    }
                    (v, _) => v,
                }
            }
        };
        match verdict {
            Verdict::Block(reason) => {
                event.result = reason.id();
                event.published = if let Reason::TooNew { published, .. } = &reason { Some(*published) } else { None };
                event.detail = match &reason {
                    Reason::Malware { advisory } | Reason::Vulnerable { advisory } => advisory.clone(),
                    Reason::TooNew { allowed_at, .. } => allowed_at.to_string(),
                    Reason::OtherSigner { key } => key.clone(),
                    _ => String::new(),
                };
                let text = reason.explain(eco.name(), &item.package, &item.version, now());
                if may_hold && let Some(waits) = self.hold(eco.id(), &item.package, &item.version, &reason) {
                    if waits.hold.first {
                        (event.result, event.detail) = (ASKING, reason.id().into());
                        self.store.record(event);
                    }
                    let mut refused = refuse(&text);
                    refused.extensions_mut().insert(Arc::new(waits));
                    return Ok(refused);
                }
                guardian_log::info!(
                    package = item.package,
                    version = item.version,
                    ecosystem = eco.id(),
                    reason = event.result,
                    detail = event.detail,
                    project = event.project,
                    tool = event.tool,
                    "blocked"
                );
                self.store.record(event);
                return Ok(refuse(&text));
            }
            Verdict::Warn { advisory } => (event.result, event.detail) = ("warn", advisory),
            Verdict::Allow => event.result = "ok",
        }
        let (date, expected) = checked.map_or((Date::Unknown, None), |c| (c.date, c.digest));
        let counts = whole && eco.is_package(&item.file);
        // Nobody else would compare what comes from the other place.
        let away = response.status().is_redirection()
            && response.headers().get(header::LOCATION).is_some_and(|l| l.as_bytes().starts_with(b"https://"));
        let response = if away && whole && !partial && expected.is_some() { self.follow(response).await? } else { response };
        if (!counts && signed.is_none() && !(whole && expected.is_some())) || response.status().is_redirection() {
            if counts {
                self.store.record(event);
            }
            return Ok(response.map(Body::Stream));
        }
        // A part of a file has no checksum of its own. Clients that ask for parts check the listing's checksum themselves.
        let all = response.status() == StatusCode::OK;
        if !all && !(partial && response.status() == StatusCode::PARTIAL_CONTENT) && (signed.is_some() || expected.is_some()) {
            // Tools take any of these for the file, and it would come through unchecked.
            return Err(format!("the registry answered {} instead of the file", response.status()).into());
        }
        let seal: Option<Box<dyn Seal>> = match (signed, expected) {
            (Some(signed), _) if all => {
                let sum = digest::context(Algorithm::Sha256).ok_or("no checksum")?;
                Some(Box::new(Reading {
                    signed: *signed,
                    sum,
                    engine: self.clone(),
                    source: site.files().to_owned(),
                    eco,
                    package: item.package.clone(),
                    version: item.version.clone(),
                    file: item.file.clone(),
                    date,
                }))
            }
            (None, Some((a, d))) if all => digest::context(a).map(|c| Box::new(Sum(c, d)) as Box<dyn Seal>),
            _ => None,
        };
        let engine = self.clone();
        // A part of a file says nothing about how often the file was fetched.
        let file = if all { item.file.clone() } else { String::new() };
        let done = move |outcome: Result<(), _>, size: u64| {
            guardian_log::debug!(
                package = event.package,
                version = event.version,
                ecosystem = event.eco,
                project = event.project,
                ok = outcome.is_ok(),
                "downloaded"
            );
            match outcome {
                Err(Failure { result, detail }) => {
                    guardian_log::warn!(
                        package = event.package,
                        version = event.version,
                        ecosystem = event.eco,
                        detail,
                        "the file was refused at its end"
                    );
                    (event.result, event.detail) = (result, detail);
                }
                // Read for versions that are never used.
                Ok(()) if !counts => return,
                Ok(()) => (event.file, event.bytes) = (file, size as i64),
            }
            engine.store.record(event);
        };
        Ok(response.map(|inner| Body::Checked(Box::new(CheckedBody { inner, seal, held: None, size: 0, done: Some(Box::new(done)) }))))
    }

    /// Date and checksum of a file, from the database or the listing.
    async fn check(&self, site: &Site, item: &Item, auth: Option<&HeaderValue>) -> Result<Result<Checked, Reason>, Error> {
        let eco = site.eco;
        let policy = self.store.policy();
        if let Some(c) = self.store.checked(site.files(), &item.package, &item.file)? {
            // An upper limit from back then can be too vague after the wait was made longer.
            // A signature may have been added since, and older notes know nothing about one.
            let vague = matches!(c.date, Date::Before(t) if t > now() - policy.min_age);
            if !vague && (c.signed || site.is_own() || !policy.needs_signature(eco.id(), &item.package, &item.version, now())) {
                return Ok(Ok(c));
            }
        }
        if let Some(proof) = eco.named_by_checksum(&item.file) {
            return Ok(Ok(Checked {
                version: item.version.clone(),
                date: Date::Unknown,
                digest: Some((proof.algorithm, proof.digest)),
                signed: false,
            }));
        }
        let Some((host, path)) = site.listing_url(&item.package) else { return Ok(Err(Reason::UnknownDate)) };
        // The same form that installs ask for, so it is usually there already.
        let accept = eco.listing_accept("application/vnd.npm.install-v1+json");
        let query = self.query(site, &host, &path, &item.package, accept, auth);
        let served = match self.served(&query).await? {
            Outcome::Served(s) => s,
            Outcome::Answer(..) => return Ok(Err(Reason::UnknownDate)),
        };
        let base = item.file.strip_suffix(".metadata").unwrap_or(&item.file);
        if let Some(reason) = served.blocked.get(base).or_else(|| served.blocked.get(&item.version)) {
            return Ok(Err(reason.clone()));
        }
        let proof = tokio::task::block_in_place(|| eco.proof(&served.body, &item.package, &item.version, &item.file));
        let date = match &served.dates {
            // Only a file that the listing knows can have this date.
            Known::All(d)
                if proof.is_some() || base != item.file && eco.proof(&served.body, &item.package, &item.version, base).is_some() =>
            {
                Some(*d)
            }
            Known::All(_) => None,
            Known::Each(dates) => dates.get(base).or_else(|| dates.get(&item.version)).copied(),
        };
        let date = date.or(site.is_own().then_some(LATER));
        let Some(date) = date else { return Ok(Err(Reason::UnknownDate)) };
        let exact = if let Date::At(t) = date { Some(t) } else { None };
        let signature = proof.as_ref().and_then(|p| p.signature.as_ref());
        // Another repository can sign with a key of its own, which tells us nothing.
        let known = |s: &Signature| !site.is_own() || eco.signing_keys().iter().any(|k| k.id == s.key_id);
        if signature.is_some_and(|s| known(s) && !digest::signed(eco, s, exact)) {
            return Ok(Err(Reason::BadSignature));
        }
        let checked = Checked {
            version: item.version.clone(),
            date,
            signed: signature.is_some_and(known),
            digest: proof.map(|p| (p.algorithm, p.digest)),
        };
        if date != LATER {
            self.store.remember_checked(site.files(), &item.package, &item.file, checked.clone());
        }
        Ok(Ok(checked))
    }

    /// The date of a version from the file that is published with it.
    async fn check_by_probe(
        &self,
        site: &Site,
        path: &str,
        item: &Item,
        headers: &HeaderMap,
        auth: Option<&HeaderValue>,
    ) -> Result<Checked, Error> {
        let (eco, host, auth) = (site.eco, &*site.host, auth.filter(|_| site.is_own()));
        let result = |date| Checked { version: item.version.clone(), date, digest: None, signed: false };
        let mirror = self.mirror(site, host, path);
        let source = mirror.as_ref().map_or(site.source(), Target::source);
        if let Some(at) = self.store.published_at(source, &item.package, &item.version)? {
            return Ok(result(Date::At(at)));
        }
        let probe = site.probe_path(path, &item.package, &item.version);
        let own = http_date(headers);
        let at = if mirror.is_some() {
            // The file next to it, in the same place on the mirror.
            let at = match &probe {
                Some(p) if p != path => match self.mirror(site, host, p) {
                    Some(t) => mirrored(&self.upstream, &t).await.or(own),
                    None => own,
                },
                _ => own,
            };
            let date = at.map_or(Date::Unknown, Date::At);
            let waits = matches!(self.store.policy().evaluate(eco, &item.package, &item.version, date, &[], now()), Verdict::Block(_));
            match &probe {
                Some(p) if waits => last_modified(&self.upstream, host, p, None).await.or(at),
                _ => at,
            }
        } else {
            match probe {
                // The file itself is the one that tells.
                Some(p) if p == path && own.is_some() => own,
                Some(p) => last_modified(&self.upstream, host, &p, auth).await.or(own),
                None => own,
            }
        };
        let Some(at) = at else { return Ok(result(Date::Unknown)) };
        self.store.remember_published(source, &item.package, vec![(item.version.clone(), at)]);
        Ok(result(Date::At(at)))
    }
}

#[derive(Clone)]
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

/// Not looked up means not seen as new in a listing. The download itself is checked with its real date.
fn later(dates: &mut [Date]) {
    dates.iter_mut().filter(|d| **d == Date::Unknown).for_each(|d| *d = LATER);
}
const LATER: Date = Date::Before(0);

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
/// A login is sent only to the first server.
async fn last_modified(upstream: &Upstream, host: &str, path: &str, auth: Option<&HeaderValue>) -> Option<i64> {
    let mut url = format!("https://{host}{path}");
    for i in 0..4 {
        let mut request = Request::head(&url).header(header::USER_AGENT, AGENT).body(Body::Empty).ok()?;
        if let Some(a) = auth.filter(|_| i == 0) {
            request.headers_mut().insert(AUTHORIZATION, a.clone());
        }
        let r = upstream.send(request).await.ok()?;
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
    let named: Vec<HeaderName> = h
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|c| c.to_str().ok())
        .flat_map(|c| c.split(','))
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    for n in named.iter().chain(&[
        header::CONNECTION,
        header::TRANSFER_ENCODING,
        header::UPGRADE,
        header::TE,
        header::HOST,
        header::PROXY_AUTHORIZATION,
    ]) {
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
        for (text, at) in [
            ("Thu, 08 Aug 2024 05:44:24 GMT", Some(1_723_095_864)),
            ("Thu, 8 Aug 2024 05:44:24 GMT", Some(1_723_095_864)),
            ("yesterday", None),
            ("", None),
        ] {
            let h = HeaderMap::from_iter([(header::LAST_MODIFIED, HeaderValue::from_static(text))]);
            assert_eq!(http_date(&h), at, "{text}");
        }
    }
}

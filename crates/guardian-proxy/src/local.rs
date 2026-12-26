//! The way in without a certificate that macOS has to trust: tools are told to use a server on this Mac.
//!
//! Every registry has its place below one address, see [`guardian_registry::Ecosystem::mounts`]. Only programs on this
//! Mac get an answer, and only to reading. With a certificate, which only the tools are told about, they can tell that
//! it is us. Without one they cannot.

use crate::{Authority, Engine, Error, Origin, body::Body, site::Site};
use guardian_registry::Ecosystem;
use http::{Method, Request, Response, StatusCode, Uri, header};
use hyper::{body::Incoming, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    collections::HashMap,
    convert::Infallible,
    io,
    net::SocketAddr,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpListener,
    sync::Semaphore,
    time::Sleep,
};
use tokio_rustls::TlsAcceptor;

/// The addresses of this Mac that the server has, by number: a name such as `localhost` could mean another one.
pub const ADDRESSES: [&str; 2] = ["127.0.0.1", "::1"];
/// Connections at once. Whoever comes next waits.
const OPEN: usize = 128;
/// Of these, for the programs of one user, so that they cannot take every place from those of others.
const OPEN_FOR_ONE: usize = 96;
/// How long a connection may take for its greeting or for the next request, also while it is idle, and for how long it
/// may take nothing of an answer. After twice as long, it is closed with its next answer, so that those who wait for a
/// place get one.
const PATIENCE: Duration = Duration::from_secs(30);

/// The certificate of this server, kept in `dir`. macOS is never told to trust its root.
pub fn certificate(dir: &Path) -> Result<Authority, Error> {
    Authority::open_for_tools(dir, "Guardian Shield local", &ADDRESSES)
}

#[derive(Clone)]
pub struct Local {
    engine: Arc<Engine>,
    /// `None` answers without encryption.
    tls: Option<TlsAcceptor>,
    open: Arc<Semaphore>,
    /// How many connections each user holds.
    held: Arc<Mutex<HashMap<Option<u32>, usize>>>,
    for_one: usize,
    patience: Duration,
}

/// One of the places of a user, free again when this goes.
struct Place(Arc<Mutex<HashMap<Option<u32>, usize>>>, Option<u32>);
impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = held.get_mut(&self.1) {
            *n -= 1;
        }
    }
}

impl Local {
    pub fn new(engine: Arc<Engine>, authority: Option<&Authority>) -> Self {
        let tls = authority.map(|a| {
            engine.refuse(a);
            let mut config = (*a.server).clone();
            // One request at a time for each connection, so an idle one can be told apart and closed.
            config.alpn_protocols = vec![b"http/1.1".to_vec()];
            TlsAcceptor::from(Arc::new(config))
        });
        Self { engine, tls, open: Arc::new(Semaphore::new(OPEN)), held: Arc::default(), for_one: OPEN_FOR_ONE, patience: PATIENCE }
    }

    /// For tests.
    pub fn for_one(mut self, places: usize) -> Self {
        self.for_one = places;
        self
    }

    /// `None` when the user has all the places that one may have.
    async fn place(&self, origin: &Arc<dyn Origin>) -> Option<Place> {
        let asked = origin.clone();
        let user = tokio::task::spawn_blocking(move || asked.user()).await.ok().flatten();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let n = held.entry(user).or_default();
        (*n < self.for_one).then(|| *n += 1)?;
        Some(Place(self.held.clone(), user))
    }

    /// For tests.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Answers on a socket of this Mac, and refuses any other.
    pub async fn serve<F>(self, listener: TcpListener, origin: F) -> std::io::Result<()>
    where
        F: Fn(SocketAddr, SocketAddr) -> Arc<dyn Origin> + Send + Sync + 'static,
    {
        let here = listener.local_addr()?;
        if !here.ip().is_loopback() {
            return Err(std::io::Error::other("this server is for programs on this Mac only"));
        }
        loop {
            let Ok(open) = self.open.clone().acquire_owned().await else { return Ok(()) };
            let (stream, peer) = match listener.accept().await {
                Ok(s) => s,
                // Out of file handles, for example. Trying again at once would only burn CPU.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            let _ = stream.set_nodelay(true);
            let (this, origin) = (self.clone(), origin(peer, here));
            tokio::spawn(async move {
                let _open = open;
                let Some(_place) = this.place(&origin).await else {
                    guardian_log::debug!("refused a connection to the local server: its user has too many");
                    return;
                };
                let done = match &this.tls {
                    Some(tls) => match tokio::time::timeout(this.patience, tls.accept(stream)).await {
                        Ok(Ok(stream)) => this.connection(stream, here.port(), origin).await,
                        Ok(Err(e)) => Err(e.into()),
                        Err(e) => Err(e.into()),
                    },
                    None => this.connection(stream, here.port(), origin).await,
                };
                if let Err(e) = done {
                    guardian_log::debug!("a connection to the local server ended: {e}");
                }
            });
        }
    }

    async fn connection<S>(&self, stream: S, port: u16, origin: Arc<dyn Origin>) -> Result<(), Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (since, patience) = (Instant::now(), self.patience);
        let service = service_fn(move |request: Request<Incoming>| {
            let (this, origin) = (self.clone(), origin.clone());
            async move {
                let mut response = this.answer(request, port, &origin).await;
                if since.elapsed() > patience * 2 {
                    response.headers_mut().insert(header::CONNECTION, header::HeaderValue::from_static("close"));
                }
                Ok::<_, Infallible>(response)
            }
        });
        let mut server = hyper::server::conn::http1::Builder::new();
        server.timer(TokioTimer::new()).header_read_timeout(patience);
        Ok(server.serve_connection(TokioIo::new(Taking { stream, patience, waiting: None }), service).await?)
    }

    async fn answer(&self, mut request: Request<Incoming>, port: u16, origin: &Arc<dyn Origin>) -> Response<Body> {
        let ours = [format!("127.0.0.1:{port}"), format!("[::1]:{port}")];
        let mut names = request.headers().get_all(header::HOST).iter();
        let named = names.next().and_then(|n| n.to_str().ok()).filter(|_| names.next().is_none());
        // A web page can make a name of its own point here. Then it says that name.
        let Some(named) = named.filter(|n| ours.iter().any(|o| o == n) && request.uri().authority().is_none()) else {
            return plain(StatusCode::MISDIRECTED_REQUEST, "this server is only asked by its address");
        };
        // Only browsers send these, and no web page has anything to ask here.
        if request.headers().contains_key(header::ORIGIN) || request.headers().contains_key("sec-fetch-site") {
            return plain(StatusCode::FORBIDDEN, "not for web pages");
        }
        let asked = request.uri().path_and_query().map_or("/", |p| p.as_str());
        let Some((eco, host, path)) = place(asked).filter(|(eco, host, path)| eco.offers(host, path)) else {
            return plain(StatusCode::NOT_FOUND, "nothing is here");
        };
        let only_asks = request.method() == Method::POST && eco.only_asks(path.split('?').next().unwrap_or_default());
        if !matches!(*request.method(), Method::GET | Method::HEAD) && !only_asks {
            return plain(
                StatusCode::METHOD_NOT_ALLOWED,
                "Guardian Shield only hands out packages here. Publish with the address of the registry itself.",
            );
        }
        let Ok(path) = path.parse::<Uri>() else { return plain(StatusCode::BAD_REQUEST, "the address cannot be read") };
        let base = format!("{}://{named}", if self.tls.is_some() { "https" } else { "http" });
        *request.uri_mut() = path;
        let headers = request.headers_mut();
        headers.remove(header::COOKIE);
        headers.remove(header::PROXY_AUTHORIZATION);
        // Without encryption, whoever stands in for this server would get it.
        if self.tls.is_none() {
            headers.remove(header::AUTHORIZATION);
        }
        let site = Site::public(eco, host).at(&base);
        let mut response = self.engine.handle(&site, origin, request).await;
        // We send no cookie to a registry, and what it sets is for its own name, which tools cannot use at this address.
        response.headers_mut().remove(header::SET_COOKIE);
        // A registry that sends a tool to another of its addresses has to send it here.
        let to = response.headers().get(header::LOCATION).and_then(|l| moved(&base, l.to_str().ok()?));
        if let Some(to) = to.and_then(|t| t.parse().ok()) {
            response.headers_mut().insert(header::LOCATION, to);
        }
        response
    }
}

/// Gives up on a tool that does not take what it asked for. It would hold its place, and the registry's answer, for good.
struct Taking<S> {
    stream: S,
    patience: Duration,
    /// Runs while something waits to be taken.
    waiting: Option<Pin<Box<Sleep>>>,
}

impl<S> Taking<S> {
    fn wait<T>(&mut self, cx: &mut Context, done: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if done.is_ready() {
            self.waiting = None;
            return done;
        }
        let waiting = self.waiting.get_or_insert_with(|| Box::pin(tokio::time::sleep(self.patience)));
        match waiting.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(io::ErrorKind::TimedOut.into())),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Taking<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context, buf: &mut ReadBuf) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}
impl<S: AsyncWrite + Unpin> AsyncWrite for Taking<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context, buf: &[u8]) -> Poll<io::Result<usize>> {
        let done = Pin::new(&mut self.stream).poll_write(cx, buf);
        self.wait(cx, done)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        let done = Pin::new(&mut self.stream).poll_flush(cx);
        self.wait(cx, done)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

fn mounts() -> impl Iterator<Item = (&'static dyn Ecosystem, &'static str, &'static str)> {
    guardian_registry::ALL.iter().flat_map(|e| e.mounts().iter().map(move |(start, host)| (*e, *start, *host)))
}

/// Which registry a path is for, and the path there.
fn place(asked: &str) -> Option<(&'static dyn Ecosystem, &'static str, &str)> {
    let (eco, host, path) = match asked.strip_prefix("/_") {
        Some(_) => mounts().filter(|(_, start, _)| !start.is_empty()).find_map(|(eco, start, host)| {
            // The whole part, so that `_pypi` does not take what is for `_pypi-files`.
            let path = asked[1..].strip_prefix(start).filter(|p| p.starts_with('/'))?;
            Some((eco, host, path))
        })?,
        None => mounts().find(|(_, start, _)| start.is_empty()).map(|(eco, _, host)| (eco, host, asked))?,
    };
    // Exactly one slash: anything else could be read as another server.
    (path.starts_with('/') && !path.starts_with("//")).then_some((eco, host, path))
}

/// Where this server has an address of a public registry. `base` is the address of the server.
pub fn moved(base: &str, url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    mounts().find_map(|(_, start, host)| {
        let path = rest.strip_prefix(host).filter(|p| p.is_empty() || p.starts_with('/'))?;
        Some(if start.is_empty() { format!("{base}{path}") } else { format!("{base}/{start}{path}") })
    })
}

fn plain(status: StatusCode, text: &str) -> Response<Body> {
    let mut response = Response::new(bytes::Bytes::from(serde_json::json!({ "error": text }).to_string()).into());
    *response.status_mut() = status;
    response.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static("application/json"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_leads_to_one_registry_or_nowhere() {
        let to = |path: &'static str| place(path).map(|(_, host, path)| (host, path));
        for (asked, expected) in [
            ("/lodash", Some(("registry.npmjs.org", "/lodash"))),
            ("/@a%2fb?x=1", Some(("registry.npmjs.org", "/@a%2fb?x=1"))),
            ("/-/npm/v1/security/audits/quick", Some(("registry.npmjs.org", "/-/npm/v1/security/audits/quick"))),
            ("/pypi", Some(("registry.npmjs.org", "/pypi"))),
            ("/_pypi/simple/a/", Some(("pypi.org", "/simple/a/"))),
            ("/_pypi-files/packages/x", Some(("files.pythonhosted.org", "/packages/x"))),
            ("/_maven/maven2/org/a/b/1/b-1.pom", Some(("repo.maven.apache.org", "/maven2/org/a/b/1/b-1.pom"))),
            ("/_repo1/maven2/a/", Some(("repo1.maven.org", "/maven2/a/"))),
            (
                "/_google/dl/android/maven2/androidx/core/core/1.0/core-1.0.aar",
                Some(("dl.google.com", "/dl/android/maven2/androidx/core/core/1.0/core-1.0.aar")),
            ),
            ("/_gradle-plugins/m2/a/b/1/b-1.pom", Some(("plugins.gradle.org", "/m2/a/b/1/b-1.pom"))),
            ("/_cargo/config.json", Some(("index.crates.io", "/config.json"))),
            ("/_crates/crates/a/1/download", Some(("static.crates.io", "/crates/a/1/download"))),
            ("/_pypi", None),
            ("/_pypix/simple/", None),
            ("/_mavenx/maven2/", None),
            ("/_maven-/maven2/", None),
            ("/_google@evil.test/", None),
            ("/_gradle-plugins", None),
            ("/_pypi//evil.test/", None),
            ("/_pypi@evil.test/", None),
            ("/_unknown/a", None),
            ("//evil.test/a", None),
            ("*", None),
        ] {
            assert_eq!(to(asked), expected, "{asked}");
        }
    }

    #[test]
    fn google_hands_out_only_its_repository() {
        let offered = |asked: &str| place(asked).is_some_and(|(eco, host, path)| eco.offers(host, path));
        for yes in [
            "/_google/dl/android/maven2/androidx/core/core/1.0/core-1.0.aar",
            "/_google/dl/android/maven2/androidx/core/core/maven-metadata.xml?x=1",
            "/_google/android/maven2/androidx/core/core/1.0/core-1.0.pom",
            "/_maven/maven2/org/a/b/1/b-1.jar",
            "/_gradle-plugins/m2/a/b/1/b-1.pom",
            "/lodash",
        ] {
            assert!(offered(yes), "{yes}");
        }
        for no in [
            "/_google/chrome/mac/googlechrome.dmg",
            "/_google/dl/android/studio/ide-zips/1/android-studio.dmg",
            "/_google/dl/android/maven2",
            "/_google/dl/android/maven2/../../chrome/mac/x.dmg",
            "/_google/dl/android/maven2/%2e%2e/%2e%2e/chrome/mac/x.dmg",
            "/_google/dl/android/maven2%2f../chrome",
            "/_google/dl/android/maven2//chrome",
            "/_google/dl/android/maven2/a\\b",
            "/_google/dl/android/maven2x/a",
            "/_google/",
            "/_gradle-plugins/api/plugins",
            "/_gradle-plugins/plugin/org.x",
            "/_maven/",
            "/_maven/index.html",
            "/_repo1/",
        ] {
            assert!(!offered(no), "{no}");
        }
    }

    #[test]
    fn maven_links_move_to_their_own_start() {
        let here = |url: &str| moved("https://127.0.0.1:1", url);
        for (url, expected) in [
            ("https://repo.maven.apache.org/maven2/a/b/1/b-1.pom", "https://127.0.0.1:1/_maven/maven2/a/b/1/b-1.pom"),
            ("https://repo1.maven.org/maven2/a/", "https://127.0.0.1:1/_repo1/maven2/a/"),
            ("https://dl.google.com/dl/android/maven2/a/", "https://127.0.0.1:1/_google/dl/android/maven2/a/"),
            ("https://plugins.gradle.org/m2/a/", "https://127.0.0.1:1/_gradle-plugins/m2/a/"),
        ] {
            assert_eq!(here(url).as_deref(), Some(expected), "{url}");
        }
        assert_eq!(here("https://repo.maven.apache.org.evil.test/maven2/"), None);
    }

    #[test]
    fn only_addresses_of_our_registries_move() {
        let here = |url: &str| moved("http://127.0.0.1:1", url);
        assert_eq!(here("https://registry.npmjs.org/a").unwrap(), "http://127.0.0.1:1/a");
        assert_eq!(here("https://static.crates.io/crates").unwrap(), "http://127.0.0.1:1/_crates/crates");
        for other in ["https://registry.npmjs.org.evil.test/a", "https://crates.io/x", "http://pypi.org/a", "/relative"] {
            assert_eq!(here(other), None, "{other}");
        }
    }
}

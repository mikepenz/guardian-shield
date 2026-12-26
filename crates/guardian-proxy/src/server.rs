//! The ways in: as an explicit proxy, or with a connection that was already redirected to us.

use crate::{
    Authority, Engine, Error, Origin,
    body::Body,
    site::{Own, Site, Sites},
};
use bytes::Bytes;
use guardian_registry::{Address, Ecosystem};
use http::{Method, Request, Response, StatusCode};
use hyper::{body::Incoming, service::service_fn};
use hyper_util::{
    rt::{TokioExecutor, TokioIo, TokioTimer},
    server::conn::auto,
};
use std::{
    convert::Infallible,
    pin::Pin,
    sync::{Arc, RwLock},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::TlsAcceptor;

#[derive(Clone)]
pub struct Server {
    engine: Arc<Engine>,
    tls: TlsAcceptor,
    own: Arc<RwLock<Arc<Added>>>,
}

/// The repositories that a person added, with a certificate only for them.
#[derive(Default)]
struct Added {
    sites: Sites,
    tls: Option<TlsAcceptor>,
}

/// The registry a host name stands for.
pub fn registry(host: &str) -> Option<(&'static dyn Ecosystem, &'static str)> {
    guardian_registry::for_host(host)
}

/// Every name of a registry, in a stable order.
pub fn hosts() -> Vec<&'static str> {
    guardian_registry::names()
}

impl Server {
    pub fn new(engine: Arc<Engine>, authority: &Authority) -> Self {
        engine.refuse(authority);
        Self { engine, tls: authority.server.clone().into(), own: Arc::default() }
    }

    /// Replaces the repositories that are checked besides the public ones.
    pub fn add(&self, all: Vec<Own>, authority: Option<&Authority>) {
        authority.into_iter().for_each(|a| self.refuse(a));
        let added = Added { sites: Sites::new(all), tls: authority.map(|a| a.server.clone().into()) };
        *self.own.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(added);
    }
    /// For certificates that are not served yet, but may be trusted already.
    pub fn refuse(&self, authority: &Authority) {
        self.engine.refuse(authority);
    }
    fn own(&self) -> Arc<Added> {
        self.own.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// The ecosystem of a server whose connections are checked.
    pub fn ecosystem(&self, host: &str) -> Option<&'static str> {
        registry(host).map(|(e, _)| e.id()).or_else(|| self.own().sites.ecosystem(host))
    }
    /// Whether connections to a server are checked. `host` has a port if it is not the usual one.
    pub fn checks(&self, host: &str) -> bool {
        registry(host).is_some() || self.own().sites.has(host)
    }

    /// Whether this Mac does not trust the certificate of a server. Then nothing could be fetched from it. A server that
    /// does not answer now may do so later.
    pub async fn distrusts(&self, host: &str) -> bool {
        let Ok(request) = Request::get(format!("https://{host}/")).body(Body::Empty) else { return false };
        let answer = tokio::time::timeout(Duration::from_secs(10), self.engine.upstream.send(request)).await;
        matches!(answer, Ok(Err(e)) if crate::upstream::untrusted(&*e))
    }

    pub fn store(&self) -> &guardian_core::Store {
        &self.engine.store
    }

    /// Ends the TLS of a connection to a registry and answers its requests.
    pub async fn registry<S>(&self, stream: S, host: &str, origin: Arc<dyn Origin>) -> Result<(), Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let added = self.own();
        let public = registry(host);
        let tls = match public {
            Some(_) => &self.tls,
            None => added.tls.as_ref().filter(|_| added.sites.has(host)).ok_or("not a registry")?,
        };
        let stream = tokio::time::timeout(Duration::from_secs(15), tls.accept(stream)).await??;
        let public = public.map(|(eco, host)| Site::public(eco, host));
        let host: Arc<str> = host.into();
        let service = service_fn(move |request: Request<Incoming>| {
            let (engine, origin, added, public, host) = (self.engine.clone(), origin.clone(), added.clone(), public.clone(), host.clone());
            async move {
                // Otherwise a request could be checked for one registry and answered by another.
                let named =
                    request.uri().authority().map(|a| a.as_str()).or_else(|| request.headers().get(http::header::HOST)?.to_str().ok());
                let named = named.map(|n| n.strip_suffix(":443").unwrap_or(n).to_owned()).unwrap_or_default();
                let same = match &public {
                    Some(site) => registry(&named).is_some_and(|(_, h)| *h == *site.host),
                    // One address can be written in several ways.
                    None => Address::parse(&format!("https://{named}")).is_some_and(|a| a.authority().eq_ignore_ascii_case(&host)),
                };
                if !same {
                    return Ok::<_, Infallible>(plain(StatusCode::MISDIRECTED_REQUEST, "wrong host"));
                }
                let site = public.as_ref().or_else(|| added.sites.find(&host, request.uri().path()));
                Ok(match site {
                    Some(site) => engine.handle(site, &origin, request).await,
                    None => engine.pass(&host, request).await,
                })
            }
        });
        let mut server = auto::Builder::new(TokioExecutor::new());
        server.http1().timer(TokioTimer::new());
        server.http2().timer(TokioTimer::new()).initial_stream_window_size(1 << 20).initial_connection_window_size(4 << 20);
        server.serve_connection(TokioIo::new(stream), service).await
    }

    /// Runs an HTTP proxy. Connections to registries are checked, all others are passed through unread.
    pub async fn proxy(self, listener: TcpListener) -> std::io::Result<()> {
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(s) => s,
                // Out of file handles, for example. Trying again at once would only burn CPU.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let _ = stream.set_nodelay(true);
            let this = self.clone();
            tokio::spawn(async move {
                let service = service_fn(|request| this.clone().connect(request));
                let _ = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .serve_connection(TokioIo::new(stream), service)
                    .with_upgrades()
                    .await;
            });
        }
    }

    async fn connect(self, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
        let target = request.uri().authority().filter(|_| request.method() == Method::CONNECT).cloned();
        let Some(target) = target else { return Ok(plain(StatusCode::BAD_REQUEST, "This proxy supports only CONNECT.")) };
        let port = target.port_u16().unwrap_or(443);
        let host = if port == 443 { target.host().to_owned() } else { target.as_str().to_owned() };
        if (port == 443 || registry(target.host()).is_none()) && self.checks(&host) {
            tokio::spawn(async move {
                if let Ok(stream) = hyper::upgrade::on(request).await {
                    let _ = self.registry(TokioIo::new(stream), &host, Arc::new(crate::engine::Unknown)).await;
                }
            });
            return Ok(Response::new(Body::Empty));
        }
        match TcpStream::connect((target.host(), port)).await {
            Ok(mut upstream) => {
                tokio::spawn(async move {
                    if let Ok(client) = hyper::upgrade::on(request).await {
                        let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(client), &mut upstream).await;
                    }
                });
                Ok(Response::new(Body::Empty))
            }
            Err(e) => Ok(plain(StatusCode::BAD_GATEWAY, &e.to_string())),
        }
    }
}

/// A stream whose first bytes were read already.
pub struct Rewind<S> {
    pub first: Bytes,
    pub inner: S,
}
impl<S: AsyncRead + Unpin> AsyncRead for Rewind<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context, buf: &mut ReadBuf) -> Poll<std::io::Result<()>> {
        if self.first.is_empty() {
            return Pin::new(&mut self.inner).poll_read(cx, buf);
        }
        let n = self.first.len().min(buf.remaining());
        buf.put_slice(&self.first.split_to(n));
        Poll::Ready(Ok(()))
    }
}
impl<S: AsyncWrite + Unpin> AsyncWrite for Rewind<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Whether a client ended the connection when it saw our certificate. Some say why, others such as Node just hang up.
pub fn rejected(e: &(dyn std::error::Error + 'static)) -> bool {
    use rustls::{AlertDescription as A, Error::AlertReceived};
    let io = e.downcast_ref::<std::io::Error>();
    // The text is the only difference to a connection that ends later, which is normal.
    if io.is_some_and(|e| e.to_string() == "tls handshake eof") {
        return true;
    }
    let inner = io.and_then(|e| e.get_ref()).and_then(|e| e.downcast_ref::<rustls::Error>());
    matches!(inner, Some(AlertReceived(A::UnknownCA | A::BadCertificate | A::CertificateUnknown)))
}

fn plain(status: StatusCode, text: &str) -> Response<Body> {
    let mut r = Response::new(Bytes::copy_from_slice(text.as_bytes()).into());
    *r.status_mut() = status;
    r
}

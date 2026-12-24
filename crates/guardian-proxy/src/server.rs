//! The ways in: as an explicit proxy, or with a connection that was already redirected to us.

use crate::{Authority, Engine, Error, Origin, body::Body};
use bytes::Bytes;
use guardian_registry::Ecosystem;
use http::{Method, Request, Response, StatusCode};
use hyper::{body::Incoming, service::service_fn};
use hyper_util::{
    rt::{TokioExecutor, TokioIo, TokioTimer},
    server::conn::auto,
};
use std::{
    convert::Infallible,
    pin::Pin,
    sync::Arc,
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
}

/// The registry a host name stands for.
pub fn registry(host: &str) -> Option<(&'static dyn Ecosystem, &'static str)> {
    let eco = guardian_registry::for_host(host)?;
    Some((eco, eco.hosts().iter().copied().find(|h| h.eq_ignore_ascii_case(host))?))
}

/// Every registry host, in a stable order.
pub fn hosts() -> Vec<&'static str> {
    guardian_registry::ALL.iter().flat_map(|e| e.hosts()).copied().collect()
}

impl Server {
    pub fn new(engine: Arc<Engine>, authority: &Authority) -> Self {
        Self { engine, tls: authority.server.clone().into() }
    }

    pub fn store(&self) -> &guardian_core::Store {
        &self.engine.store
    }

    /// Ends the TLS of a connection to a registry and answers its requests.
    pub async fn registry<S>(&self, stream: S, host: &str, origin: Arc<dyn Origin>) -> Result<(), Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (eco, host) = registry(host).ok_or("not a registry")?;
        let stream = tokio::time::timeout(Duration::from_secs(15), self.tls.accept(stream)).await??;
        let service = service_fn(move |request: Request<Incoming>| {
            let (engine, origin) = (self.engine.clone(), origin.clone());
            async move {
                // Otherwise a request could be checked for one registry and answered by another.
                let named = request.uri().host().or_else(|| request.headers().get(http::header::HOST)?.to_str().ok()?.split(':').next());
                if !named.is_some_and(|n| n.eq_ignore_ascii_case(host)) {
                    return Ok::<_, Infallible>(plain(StatusCode::MISDIRECTED_REQUEST, "wrong host"));
                }
                Ok(engine.handle(eco, host, &origin, request).await)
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
                let _ = hyper::server::conn::http1::Builder::new().timer(TokioTimer::new()).serve_connection(TokioIo::new(stream), service).with_upgrades().await;
            });
        }
    }

    async fn connect(self, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
        let target = request.uri().authority().filter(|_| request.method() == Method::CONNECT).cloned();
        let Some(target) = target else { return Ok(plain(StatusCode::BAD_REQUEST, "This proxy supports only CONNECT.")) };
        let port = target.port_u16().unwrap_or(443);
        if port == 443 && registry(target.host()).is_some() {
            tokio::spawn(async move {
                if let Ok(stream) = hyper::upgrade::on(request).await {
                    let _ = self.registry(TokioIo::new(stream), target.host(), Arc::new(crate::engine::Unknown)).await;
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

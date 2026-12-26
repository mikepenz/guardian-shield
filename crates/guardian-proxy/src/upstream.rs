//! Connections to the real registries: verified TLS, HTTP/2 where offered, reused across requests.

use crate::{Error, body::Body, ca};
use http::{Request, Response, Uri};
use hyper::{
    body::Incoming,
    rt::{Read, ReadBufCursor, Write},
};
use hyper_util::{
    client::legacy::{
        Client,
        connect::{Connected, Connection, HttpConnector},
    },
    rt::{TokioExecutor, TokioIo, TokioTimer},
};
use rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs, pki_types::ServerName};
use rustls_platform_verifier::BuilderVerifierExt;
use std::{
    collections::{BTreeSet, HashMap},
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, RwLock},
    task::{Context, Poll},
    time::Duration,
};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};

/// The keys of certificates that this Mac made to stand for servers, as [`ca::key_of`] names them.
type Own = Arc<RwLock<BTreeSet<String>>>;

/// Every copy shares the connections and the keys it refuses.
#[derive(Clone)]
pub struct Upstream(Client<Connector, Body>, Own);

impl Upstream {
    /// Trusts what macOS trusts, so company networks with their own certificates work.
    pub fn new() -> Result<Self, Error> {
        let config = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into()).with_safe_default_protocol_versions()?;
        Ok(Self::with(config.with_platform_verifier()?.with_no_client_auth(), HashMap::new()))
    }

    /// For tests: trusts only `roots` and connects each host to the given address.
    pub fn fixed(roots: RootCertStore, addresses: HashMap<String, SocketAddr>) -> Result<Self, Error> {
        let config = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into()).with_safe_default_protocol_versions()?;
        Ok(Self::with(config.with_root_certificates(roots).with_no_client_auth(), addresses))
    }

    fn with(mut tls: ClientConfig, addresses: HashMap<String, SocketAddr>) -> Self {
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_nodelay(true);
        http.set_connect_timeout(Some(Duration::from_secs(10)));
        let own = Own::default();
        let connector = Connector { http, tls: Arc::new(tls).into(), addresses: addresses.into(), own: own.clone() };
        let client = Client::builder(TokioExecutor::new())
            .pool_timer(TokioTimer::new())
            .timer(TokioTimer::new())
            .pool_idle_timeout(Duration::from_secs(60))
            // Room for many downloads at once on one connection. Each holds at most its own window, so that a few that
            // nobody reads cannot stop all the others.
            .http2_initial_stream_window_size(2 << 20)
            .http2_initial_connection_window_size(1 << 30)
            .http2_keep_alive_interval(Duration::from_secs(20))
            .build(connector);
        Self(client, own)
    }

    /// Accepts no server with one of these keys from now on. macOS trusts our certificates, so without this, someone with
    /// a copy of their keys could stand in for a registry towards us. Returns all of them if any was new.
    pub fn refuse(&self, keys: impl IntoIterator<Item = String>) -> Option<Vec<String>> {
        let mut own = self.1.write().unwrap_or_else(|e| e.into_inner());
        let before = own.len();
        own.extend(keys);
        (own.len() > before).then(|| own.iter().cloned().collect())
    }

    pub async fn send(&self, request: Request<Body>) -> Result<Response<Incoming>, Error> {
        // Only the wait for an answer is limited. Large downloads may take as long as they need.
        Ok(tokio::time::timeout(Duration::from_secs(60), self.0.request(request)).await.map_err(|_| "the registry did not answer")??)
    }
}

/// Whether a request failed since this Mac does not trust the certificate of the server.
pub fn untrusted(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(e);
    while let Some(e) = next {
        if matches!(e.downcast_ref(), Some(rustls::Error::InvalidCertificate(_))) {
            return true;
        }
        // An I/O error leaves out the one inside of it when it is asked for its source.
        let inner = e.downcast_ref::<io::Error>().and_then(|e| e.get_ref());
        next = inner.map(|e| e as &(dyn std::error::Error + 'static)).or_else(|| e.source());
    }
    false
}

#[derive(Clone)]
struct Connector {
    http: HttpConnector,
    tls: TlsConnector,
    addresses: Arc<HashMap<String, SocketAddr>>,
    own: Own,
}

impl tower_service::Service<Uri> for Connector {
    type Response = Io;
    type Error = Error;
    type Future = Pin<Box<dyn Future<Output = Result<Io, Error>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let mut this = self.clone();
        Box::pin(async move {
            if uri.scheme_str() != Some("https") {
                return Err("only HTTPS registries are supported".into());
            }
            let host = uri.host().ok_or("no host")?.to_owned();
            let tcp = match this.addresses.get(&host) {
                Some(address) => TcpStream::connect(address).await?,
                None => this.http.call(uri).await?.into_inner(),
            };
            // An IPv6 address stands in brackets there.
            let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned())?;
            let stream = tokio::time::timeout(Duration::from_secs(10), this.tls.connect(name, tcp)).await??;
            // Before anything is sent. The handshake has shown that the server holds the key.
            let key = stream.get_ref().1.peer_certificates().and_then(|c| c.first()).and_then(ca::key_of);
            if key.is_none_or(|k| this.own.read().unwrap_or_else(|e| e.into_inner()).contains(&k)) {
                return Err(format!("{host} showed a certificate made on this Mac, so it is not the real server").into());
            }
            Ok(Io(TokioIo::new(stream)))
        })
    }
}

struct Io(TokioIo<TlsStream<TcpStream>>);

impl Connection for Io {
    fn connected(&self) -> Connected {
        let h2 = self.0.inner().get_ref().1.alpn_protocol() == Some(b"h2");
        if h2 { Connected::new().negotiated_h2() } else { Connected::new() }
    }
}
impl Read for Io {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context, buf: ReadBufCursor) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}
impl Write for Io {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context, buf: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

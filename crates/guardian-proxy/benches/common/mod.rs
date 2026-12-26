//! What the benchmarks of the proxy share: a registry that answers at once, behind TLS, and the proxy in front of it.

#![allow(dead_code)]

use bytes::Bytes;

use guardian_core::{DAY, Store};
use guardian_proxy::{Authority, Engine, Upstream, body::Body, engine::Unknown, now, server};
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper_util::{rt::TokioExecutor, rt::TokioIo, server::conn::auto};
use rustls::{
    RootCertStore, ServerConfig,
    crypto::aws_lc_rs as provider,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{collections::HashMap, convert::Infallible, net::SocketAddr, sync::Arc, sync::Mutex};
use tokio::net::TcpListener;

pub type Files = Arc<Mutex<HashMap<String, (Vec<(&'static str, String)>, Bytes)>>>;

#[derive(Clone, Default)]
pub struct Registry(pub Files);

impl Registry {
    pub fn put(&self, url: &str, headers: &[(&'static str, String)], body: impl Into<Bytes>) {
        self.0.lock().unwrap().insert(url.into(), (headers.to_vec(), body.into()));
    }
    async fn answer(self, r: Request<hyper::body::Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
        let host = r.uri().host().or_else(|| r.headers().get("host")?.to_str().ok()).unwrap_or_default();
        let url = format!("{host}{}", r.uri().path());
        let file = self.0.lock().unwrap().get(&url).cloned();
        let mut out = Response::new(Full::default());
        match file {
            Some((headers, body)) => {
                for (k, v) in headers {
                    out.headers_mut().insert(k, v.parse().unwrap());
                }
                *out.body_mut() = Full::new(body);
            }
            None => *out.status_mut() = StatusCode::NOT_FOUND,
        }
        Ok(out)
    }
}

pub const NPM: &str = "registry.npmjs.org";
pub const SHORT: (&str, &str) = ("accept", "application/vnd.npm.install-v1+json; q=1.0, */*");

pub struct Stack {
    pub registry: Registry,
    pub store: Arc<Store>,
    pub engine: Arc<Engine>,
    pub client: Upstream,
    pub _dir: tempfile::TempDir,
}

pub fn trust(pem: &str) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
    roots
}

pub async fn setup() -> Stack {
    let hosts = server::hosts();
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(hosts.iter().map(|h| (*h).to_owned()).collect::<Vec<_>>()).unwrap().self_signed(&key).unwrap();
    let mut tls = ServerConfig::builder_with_provider(provider::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    tls.alpn_protocols = vec![b"h2".to_vec()];
    let tls = Arc::new(tls);
    let registry = Registry::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let served = registry.clone();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let (tls, registry) = (tokio_rustls::TlsAcceptor::from(tls.clone()), served.clone());
            tokio::spawn(async move {
                let Ok(tls) = tls.accept(tcp).await else { return };
                let service = hyper::service::service_fn(move |r| registry.clone().answer(r));
                let _ = auto::Builder::new(TokioExecutor::new()).serve_connection(TokioIo::new(tls), service).await;
            });
        }
    });
    let everywhere: HashMap<String, SocketAddr> = hosts.iter().map(|h| ((*h).to_owned(), address)).collect();
    let upstream = Upstream::fixed(trust(&cert.pem()), everywhere).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("bench.db")).unwrap());
    let authority = Authority::open(dir.path(), "Guardian Shield", &hosts).unwrap();
    let engine = Engine::new(store.clone(), upstream);
    let server = server::Server::new(engine.clone(), &authority);
    let mut addresses = HashMap::new();
    for host in hosts {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        addresses.insert(host.to_owned(), listener.local_addr().unwrap());
        let server = server.clone();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let server = server.clone();
                tokio::spawn(async move { server.registry(tcp, host, Arc::new(Unknown)).await });
            }
        });
    }
    let client = Upstream::fixed(trust(&authority.root_pem), addresses).unwrap();
    Stack { registry, store, engine, client, _dir: dir }
}

pub async fn get(client: &Upstream, url: &str, headers: &[(&str, &str)]) -> (StatusCode, Bytes) {
    let mut r = Request::get(format!("https://{url}"));
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let response = client.send(r.body(Body::Empty).unwrap()).await.unwrap();
    let status = response.status();
    (status, response.into_body().collect().await.map(|b| b.to_bytes()).unwrap_or_default())
}

/// Reads a download without keeping it, so that the memory shown is the proxy's and not the client's.
pub async fn drain(client: &Upstream, url: &str) -> (StatusCode, u64) {
    let response = client.send(Request::get(format!("https://{url}")).body(Body::Empty).unwrap()).await.unwrap();
    let status = response.status();
    let mut body = response.into_body();
    let mut length = 0;
    while let Some(Ok(frame)) = body.frame().await {
        length += frame.data_ref().map_or(0, |d| d.len() as u64);
    }
    (status, length)
}

pub fn iso(at: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(at).unwrap().format(&time::format_description::well_known::Rfc3339).unwrap()
}

pub fn sha512(data: &[u8]) -> Vec<u8> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA512, data).as_ref().to_vec()
}

/// A package with `old` versions that are old enough and `new` ones from yesterday. Each file is `size` bytes.
pub fn npm(registry: &Registry, name: &str, old: usize, new: usize, size: usize) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (mut time, mut all) = (serde_json::json!({}), serde_json::json!({}));
    let content = Bytes::from(vec![b'x'; size]);
    let integrity = format!("sha512-{}", STANDARD.encode(sha512(&content)));
    let mut latest = String::new();
    for i in 0..old + new {
        let v = ver(i);
        let age = if i < old { 90 * DAY + (old - i) as i64 * 3600 } else { DAY };
        time[&v] = iso(now() - age).into();
        all[&v] = serde_json::json!({
            "name": name, "version": v, "description": "A package with a description of some length so that it looks real",
            "dependencies": {"a": "^1", "b": "^2", "c": "^3"}, "dist": {"integrity": integrity, "tarball": format!("https://{NPM}/{name}/-/{name}-{v}.tgz")}
        });
        registry.put(&format!("{NPM}/{name}/-/{name}-{v}.tgz"), &[], content.clone());
        latest = v;
    }
    let doc = serde_json::json!({"name": name, "dist-tags": {"latest": latest}, "versions": all, "time": time});
    registry.put(&format!("{NPM}/{name}"), &[("etag", "\"e\"".into()), ("cache-control", "max-age=300".into())], doc.to_string());
}

pub fn ver(i: usize) -> String {
    format!("{}.{}.{}", i / 100, i / 10 % 10, i % 10)
}

/// Reads a listing without keeping it.
pub async fn drain_listing(client: &Upstream, url: &str) -> StatusCode {
    let r = client
        .send(
            Request::get(format!("https://{url}"))
                .header("accept", "application/vnd.npm.install-v1+json; q=1.0, */*")
                .body(Body::Empty)
                .unwrap(),
        )
        .await
        .unwrap();
    let status = r.status();
    let mut body = r.into_body();
    while let Some(Ok(_)) = body.frame().await {}
    status
}

//! The whole path from a client to a registry, with a fake registry that can lie, fail and count.

use bytes::Bytes;
use guardian_core::{DAY, Store, advisory, policy::Approval};
use guardian_proxy::{Authority, Engine, Mirror, Upstream, body::Body, engine::Unknown, local, now, server, site::Own};
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper_util::{rt::TokioExecutor, rt::TokioIo, server::conn::auto};
use rustls::{
    RootCertStore, ServerConfig,
    crypto::aws_lc_rs as provider,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    collections::HashMap,
    convert::Infallible,
    net::SocketAddr,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::net::TcpListener;

type Files = Arc<Mutex<HashMap<String, (Vec<(&'static str, String)>, Bytes)>>>;

/// `host/path` to headers and content, and a log of what was asked.
#[derive(Clone, Default)]
struct Registry {
    files: Files,
    log: Arc<Mutex<Vec<String>>>,
    down: Arc<AtomicBool>,
    /// Hosts that fail.
    broken: Arc<Mutex<Vec<String>>>,
    /// Redirects.
    moved: Arc<Mutex<HashMap<String, String>>>,
}

impl Registry {
    fn put(&self, url: &str, headers: &[(&'static str, String)], body: impl Into<Bytes>) {
        self.files.lock().unwrap().insert(url.into(), (headers.to_vec(), body.into()));
    }
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
    async fn answer(self, r: Request<hyper::body::Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
        let host = r.uri().host().or_else(|| r.headers().get("host")?.to_str().ok()).unwrap_or_default();
        let (url, token) = (format!("{host}{}", r.uri().path()), r.headers().contains_key("authorization"));
        self.log.lock().unwrap().push(format!("{} {url}{}", r.method(), if token { " +token" } else { "" }));
        let mut out = Response::new(Full::default());
        // Long enough for simultaneous requests to overlap.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        if self.down.load(Ordering::Relaxed) || self.broken.lock().unwrap().iter().any(|b| b == host) {
            *out.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
            return Ok(out);
        }
        if let Some(to) = self.moved.lock().unwrap().get(&url).filter(|_| token) {
            *out.status_mut() = StatusCode::FOUND;
            out.headers_mut().insert("location", to.parse().unwrap());
            return Ok(out);
        }
        let file = self.files.lock().unwrap().get(&url).cloned();
        match file {
            Some((headers, _)) if headers.iter().any(|(k, _)| *k == "login") && !token => *out.status_mut() = StatusCode::UNAUTHORIZED,
            Some((headers, body)) if !headers.iter().any(|(k, _)| *k == "private") || token => {
                let same = headers.iter().any(|(k, v)| *k == "etag" && r.headers().get("if-none-match").is_some_and(|m| m == v.as_str()));
                for (k, v) in headers {
                    out.headers_mut().insert(k, v.parse().unwrap());
                }
                if same {
                    *out.status_mut() = StatusCode::NOT_MODIFIED;
                } else {
                    if let Some(s) = out.headers_mut().remove("status") {
                        *out.status_mut() = StatusCode::from_bytes(s.as_bytes()).unwrap();
                    }
                    *out.body_mut() = Full::new(body);
                }
            }
            _ => *out.status_mut() = StatusCode::NOT_FOUND,
        }
        Ok(out)
    }
}

struct Setup {
    /// Where the fake registry listens.
    address: SocketAddr,
    registry: Registry,
    store: Arc<Store>,
    client: Upstream,
    dir: tempfile::TempDir,
    upstream: Upstream,
    engine: Arc<Engine>,
}

const MIRROR: &str = "nexus.example";
const STORAGE: &str = "storage.example";
const KEYS: [&str; 2] = ["keys.openpgp.org", "keyserver.ubuntu.com"];

/// Starts `answer` behind TLS on a free port.
async fn listen(tls: Arc<ServerConfig>, registry: Registry) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let (tls, registry) = (tokio_rustls::TlsAcceptor::from(tls.clone()), registry.clone());
            tokio::spawn(async move {
                let Ok(tls) = tls.accept(tcp).await else { return };
                let service = hyper::service::service_fn(move |r| registry.clone().answer(r));
                let _ = auto::Builder::new(TokioExecutor::new()).serve_connection(TokioIo::new(tls), service).await;
            });
        }
    });
    address
}

fn everywhere(address: SocketAddr) -> HashMap<String, SocketAddr> {
    server::hosts().into_iter().chain([MIRROR, STORAGE]).chain(KEYS).map(|h| (h.to_owned(), address)).collect()
}

fn trust(pem: &str) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
    roots
}

async fn guard(dir: &Path, upstream: Upstream) -> (Arc<Engine>, Upstream) {
    let store = Arc::new(Store::open(&dir.join("t.db")).unwrap());
    let authority = Authority::open(dir, "Guardian Shield", &server::hosts()).unwrap();
    // One address per host, since a redirected connection carries no name of its own.
    let engine = Engine::new(store, upstream);
    let server = server::Server::new(engine.clone(), &authority);
    let mut addresses = HashMap::new();
    for host in server::hosts() {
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
    (engine, Upstream::fixed(trust(&authority.root_pem), addresses).unwrap())
}

async fn setup() -> Setup {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(
        server::hosts().iter().chain(&[MIRROR, STORAGE]).chain(&KEYS).map(|h| (*h).to_owned()).collect::<Vec<_>>(),
    )
    .unwrap()
    .self_signed(&key)
    .unwrap();
    let mut tls = ServerConfig::builder_with_provider(provider::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    tls.alpn_protocols = vec![b"h2".to_vec()];
    let registry = Registry::default();
    let address = listen(tls.into(), registry.clone()).await;
    let upstream = Upstream::fixed(trust(&cert.pem()), everywhere(address)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (engine, client) = guard(dir.path(), upstream.clone()).await;
    Setup { address, registry, store: engine.store.clone(), client, dir, upstream, engine }
}

/// Status and content, or `None` when the transfer was cut off.
async fn get(client: &Upstream, url: &str, headers: &[(&str, &str)]) -> (StatusCode, http::HeaderMap, Option<Bytes>) {
    let mut r = Request::get(format!("https://{url}"));
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let Ok(response) = client.send(r.body(Body::Empty).unwrap()).await else {
        return (StatusCode::BAD_GATEWAY, http::HeaderMap::new(), None);
    };
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.into_body().collect().await.ok().map(|b| b.to_bytes()))
}

fn iso(at: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(at).unwrap().format(&time::format_description::well_known::Rfc3339).unwrap()
}
fn http_date(at: i64) -> String {
    httpdate::fmt_http_date(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at as u64))
}
fn sha(algorithm: &'static aws_lc_rs::digest::Algorithm, data: &[u8]) -> Vec<u8> {
    aws_lc_rs::digest::digest(algorithm, data).as_ref().to_vec()
}

const NPM: &str = "registry.npmjs.org";
const SHORT: (&str, &str) = ("accept", "application/vnd.npm.install-v1+json; q=1.0, */*");

/// A package with versions of the given ages. The fake serves one form for both kinds of listing.
fn npm(registry: &Registry, name: &str, versions: &[(&str, i64)], extra: &[(&'static str, String)]) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut time = serde_json::json!({});
    let mut all = serde_json::json!({});
    for (v, age) in versions {
        let content = format!("{name}@{v}");
        let integrity = format!("sha512-{}", STANDARD.encode(sha(&aws_lc_rs::digest::SHA512, content.as_bytes())));
        time[*v] = iso(now() - age).into();
        all[*v] = serde_json::json!({"name": name, "dist": {"integrity": integrity}});
        registry.put(&format!("{NPM}/{name}/-/{name}-{v}.tgz"), extra, content);
    }
    let latest = versions.last().unwrap().0;
    let doc = serde_json::json!({"name": name, "dist-tags": {"latest": latest}, "versions": all, "time": time});
    let mut headers = vec![("etag", format!("\"{latest}\"")), ("cache-control", "max-age=300".into())];
    headers.extend_from_slice(extra);
    registry.put(&format!("{NPM}/{name}"), &headers, doc.to_string());
}

fn events(s: &Store) -> Vec<(String, String, String)> {
    s.flush();
    s.query("SELECT package, version, result FROM event ORDER BY id", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn new_versions_wait_until_approved() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY)], &[]);
    let (_, headers, body) = get(&s.client, &format!("{NPM}/a"), &[SHORT]).await;
    let doc: serde_json::Value = serde_json::from_slice(&body.unwrap()).unwrap();
    assert_eq!((doc["dist-tags"]["latest"].as_str(), doc["versions"].as_object().unwrap().len()), (Some("1.0.0"), 1));
    let etag = headers["etag"].to_str().unwrap().to_owned();
    assert_eq!(get(&s.client, &format!("{NPM}/a"), &[SHORT, ("if-none-match", &etag)]).await.0, StatusCode::NOT_MODIFIED);

    let (status, _, body) = get(&s.client, &format!("{NPM}/a/-/a-1.1.0.tgz"), &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&body.unwrap()).contains("a 1.1.0 was published 24 hours ago"));
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.0.0.tgz"), &[]).await.2.unwrap(), "a@1.0.0");

    s.registry.asked();
    s.store.flush();
    s.store
        .approve(&Approval {
            eco: Some("npm".into()),
            package: Some("a".into()),
            version: Some("1.1.0".into()),
            expires: None,
            published: None,
        })
        .unwrap();
    let (status, _, body) = get(&s.client, &format!("{NPM}/a"), &[SHORT, ("if-none-match", &etag)]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body.unwrap()).contains("1.1.0"));
    assert_eq!(s.registry.asked(), [""; 0], "the stored listing is enough");
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.1.0.tgz"), &[]).await.0, StatusCode::OK);
    s.registry.put(&format!("{NPM}/a/-/a-9.0.0.tgz"), &[], "not in the listing");
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-9.0.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
    npm(&s.registry, "old", &[("1.0.0", 30 * DAY)], &[]);
    s.registry.put(&format!("{NPM}/old/-/old-9.0.0.tgz"), &[], "not in the listing");
    assert_eq!(get(&s.client, &format!("{NPM}/old/-/old-9.0.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
    let e = |v: &str, r: &str| ("a".to_owned(), v.to_owned(), r.to_owned());
    assert_eq!(
        events(&s.store),
        [
            e("1.1.0", "too-new"),
            e("1.0.0", "ok"),
            e("1.1.0", "ok"),
            e("9.0.0", "unknown-date"),
            ("old".into(), "9.0.0".into(), "unknown-date".into())
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn other_addresses_of_a_registry_are_checked_too() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY)], &[]);
    for host in ["registry.yarnpkg.com", "registry.npmjs.com"] {
        assert_eq!(get(&s.client, &format!("{host}/a/-/a-1.1.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
        assert_eq!(get(&s.client, &format!("{host}/a/-/a-1.0.0.tgz"), &[]).await.2.unwrap(), "a@1.0.0");
    }
    let usual = "dl.google.com/dl/android/maven2/androidx/x/y";
    s.registry.put(&format!("{usual}/1.0/y-1.0.pom"), &[("last-modified", http_date(now() - 60))], "pom");
    s.registry.put("dl.google.com/android/maven2/androidx/x/y/1.0/y-1.0.pom", &[("last-modified", http_date(now() - 60))], "pom");
    for address in [usual, "dl.google.com/android/maven2/androidx/x/y"] {
        assert_eq!(get(&s.client, &format!("{address}/1.0/y-1.0.pom"), &[]).await.0, StatusCode::FORBIDDEN, "{address}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_can_wait_for_an_answer() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY), ("1.2.0", DAY)], &[]);
    let url = |v: &str| format!("{NPM}/a/-/a-{v}.tgz");
    s.store.set("hold_minutes", 1).unwrap();
    assert_eq!(get(&s.client, &url("1.1.0"), &[]).await.0, StatusCode::FORBIDDEN, "nobody can be told, so nothing waits");
    s.store.holds().listening(true, now());

    // Starts a download, and returns once it is held.
    #[allow(clippy::async_yields_async)]
    let held = async |version: &'static str| {
        let (client, address) = (s.client.clone(), url(version));
        let download = tokio::spawn(async move { get(&client, &address, &[]).await });
        // The task itself is handed back, to be awaited once a person decided.
        while s.store.holds().until("npm", "a", version, now()).is_none() || !s.store.still_asks("npm", "a", version).unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        download
    };
    let download = held("1.2.0").await;
    assert!(s.store.waiting(now()).unwrap().iter().any(|w| w.version == "1.2.0" && w.held_until.is_some()));
    s.store
        .approve(&Approval {
            eco: Some("npm".into()),
            package: Some("a".into()),
            version: Some("1.2.0".into()),
            expires: None,
            published: None,
        })
        .unwrap();
    let (status, _, body) = download.await.unwrap();
    assert_eq!((status, body.unwrap()), (StatusCode::OK, "a@1.2.0".into()), "the same request gets the file");

    s.store.approve(&Approval { eco: Some("npm".into()), package: Some("b".into()), ..Default::default() }).unwrap();
    s.store.clear_waiting(now()).unwrap();
    s.registry.put(&format!("{NPM}/a/-/a-9.0.0.tgz"), &[], "not in the listing");
    let download = held("9.0.0").await;
    s.store.keep_waiting("npm", "a", "9.0.0").unwrap();
    assert_eq!(download.await.unwrap().0, StatusCode::FORBIDDEN, "keep waiting refuses at once");
    assert_eq!(get(&s.client, &url("9.0.0"), &[]).await.0, StatusCode::FORBIDDEN, "and it is not asked about again");

    let e = |v: &str, r: &str| ("a".to_owned(), v.to_owned(), r.to_owned());
    assert_eq!(
        events(&s.store),
        [e("1.1.0", "too-new"), e("1.2.0", "ok"), e("9.0.0", "unknown-date"), e("9.0.0", "unknown-date")],
        "what was held and then allowed never counts as refused"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn malware_stays_blocked_despite_an_approval() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.0.1", 20 * DAY)], &[]);
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.0.1.tgz"), &[]).await.0, StatusCode::OK);
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.1"]}]}"#,
        )
        .unwrap()])
        .unwrap();
    s.store.approve(&Approval { eco: None, package: None, version: None, expires: None, published: None }).unwrap();
    let (status, _, body) = get(&s.client, &format!("{NPM}/a/-/a-1.0.1.tgz"), &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&body.unwrap()).contains("known malware (MAL-9)"));
    assert!(!String::from_utf8_lossy(&get(&s.client, &format!("{NPM}/a"), &[]).await.2.unwrap()).contains("1.0.1"));
    assert_eq!(s.store.find_alerts(now()).unwrap().len(), 1, "it was used before");
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_package_never_arrives_complete() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    s.registry.put(&format!("{NPM}/a/-/a-1.0.0.tgz"), &[], vec![7; 300_000]);
    let (_, _, body) = get(&s.client, &format!("{NPM}/a/-/a-1.0.0.tgz"), &[]).await;
    assert_eq!(body, None);
    assert_eq!(events(&s.store)[0].2, "bad-signature");
}

#[tokio::test(flavor = "multi_thread")]
async fn checked_packages_are_remembered_after_a_restart() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    let url = format!("{NPM}/a/-/a-1.0.0.tgz");
    get(&s.client, &url, &[]).await;
    assert_eq!(s.registry.asked().len(), 2);
    s.store.flush();
    // The listing is gone from the registry, and a second instance has only the database.
    s.registry.files.lock().unwrap().remove(&format!("{NPM}/a"));
    let (_, client) = guard(s.dir.path(), s.upstream.clone()).await;
    assert_eq!(get(&client, &url, &[]).await.2.unwrap(), "a@1.0.0");
    assert_eq!(s.registry.asked(), [format!("GET {url}")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_requests_share_one_fetch() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    let mut all = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let client = s.client.clone();
        all.spawn(async move { get(&client, &format!("{NPM}/a"), &[]).await.0 });
    }
    assert!(all.join_all().await.iter().all(|s| *s == StatusCode::OK));
    assert_eq!(s.registry.asked().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_are_sent_only_when_needed_and_private_listings_are_not_shared() {
    let s = setup().await;
    npm(&s.registry, "open", &[("1.0.0", 30 * DAY)], &[]);
    npm(&s.registry, "secret", &[("1.0.0", 30 * DAY)], &[("private", "1".into())]);
    let token = ("authorization", "Bearer x");
    assert_eq!(get(&s.client, &format!("{NPM}/open"), &[token]).await.0, StatusCode::OK);
    assert_eq!(s.registry.asked(), [format!("GET {NPM}/open")]);
    assert_eq!(get(&s.client, &format!("{NPM}/secret"), &[token]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("{NPM}/secret"), &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&s.client, &format!("{NPM}/secret/-/secret-1.0.0.tgz"), &[token]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("{NPM}/secret/-/secret-1.0.0.tgz"), &[]).await.0, StatusCode::NOT_FOUND);
    s.store.flush();
    assert_eq!(s.store.query("SELECT key FROM listing WHERE key LIKE '%secret%'", [], |r| r.get::<_, String>(0)).unwrap(), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn stored_listing_is_used_while_the_registry_is_down() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    get(&s.client, &format!("{NPM}/a"), &[]).await;
    s.store.refresh_listing(&format!("{NPM}/a|application/json"), 0, 0);
    s.store.flush();
    s.registry.down.store(true, Ordering::Relaxed);
    let (_, client) = guard(s.dir.path(), s.upstream.clone()).await;
    assert_eq!(get(&client, &format!("{NPM}/a"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&client, &format!("{NPM}/b"), &[]).await.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test(flavor = "multi_thread")]
async fn go_malware_that_the_mirror_took_down_is_refused_not_missing() {
    let s = setup().await;
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"Go","name":"a.io/Bad"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"}]}]}]}"#,
        )
        .unwrap()])
        .unwrap();
    let get = |path: &'static str| get(&s.client, path, &[]);
    // With a 404, `go` would fetch the module from where its path points.
    for path in [
        "proxy.golang.org/a.io/!bad/@v/list",
        "proxy.golang.org/a.io/!bad/@latest",
        "proxy.golang.org/a.io/!bad/@v/v1.0.0.info",
        "proxy.golang.org/a.io/!bad/@v/v1.0.0.mod",
        "proxy.golang.org/a.io/!bad/@v/v1.0.0.zip",
        "proxy.golang.org/a.io/!bad/@v/main.info",
        "proxy.golang.org/cached-only/a.io/!bad/@v/v1.0.0.info",
    ] {
        assert_eq!(get(path).await.0, StatusCode::FORBIDDEN, "{path}");
    }
    // What nobody reported is simply not there, so `go` goes on.
    for path in ["proxy.golang.org/a.io/!good/@v/list", "proxy.golang.org/a.io/!good/@v/v1.0.0.info"] {
        assert_eq!(get(path).await.0, StatusCode::NOT_FOUND, "{path}");
    }
    assert!(events(&s.store).iter().any(|(p, v, r)| (p.as_str(), v.as_str(), r.as_str()) == ("a.io/Bad", "v1.0.0", "malware")));
}

#[tokio::test(flavor = "multi_thread")]
async fn new_go_modules_are_refused_in_a_way_that_go_does_not_go_around() {
    let s = setup().await;
    let base = "proxy.golang.org/a.io/!b/@v";
    s.registry.put(&format!("{base}/list"), &[], "v1.0.0\nv1.1.0\nv1.2.0\n");
    for (v, age) in [("v1.0.0", 30 * DAY), ("v1.1.0", DAY), ("v1.2.0", DAY)] {
        // The mirror says when it first had a version on these two, not on the list or the `.info`.
        let dated = [("last-modified", http_date(now() - age))];
        s.registry.put(&format!("{base}/{v}.mod"), &dated, "module a.io/B");
        s.registry.put(&format!("{base}/{v}.zip"), &dated, format!("zip {v}"));
    }
    // A large one is kept elsewhere, and the mirror says nothing about its age there.
    let moved = [("status", "302".to_owned()), ("location", format!("https://{STORAGE}/large.zip"))];
    s.registry.put(&format!("{base}/v1.2.0.zip"), &moved, "");

    assert_eq!(get(&s.client, &format!("{base}/list"), &[]).await.2.unwrap(), "v1.0.0\n");
    assert_eq!(get(&s.client, &format!("{base}/v1.0.0.zip"), &[]).await.2.unwrap(), "zip v1.0.0");
    // `go` asks another source after 404 and 410 only.
    for new in [format!("{base}/v1.1.0.zip"), format!("{base}/v1.2.0.zip")] {
        let (status, headers, _) = get(&s.client, &new, &[]).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{new}");
        assert!(!headers.contains_key("location"), "{new}");
    }
    assert_eq!(get(&s.client, &format!("{base}/v1.1.0.mod"), &[]).await.0, StatusCode::OK, "go reads these to choose");
    assert_eq!(
        events(&s.store).iter().map(|(_, v, r)| (v.as_str(), r.as_str())).collect::<Vec<_>>(),
        [("v1.0.0", "ok"), ("v1.1.0", "too-new"), ("v1.2.0", "too-new")]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn new_nuget_packages_are_refused_on_every_path() {
    let s = setup().await;
    let (api, cdn) = ("api.nuget.org", "globalcdn.nuget.org");
    let flat = format!("{api}/v3-flatcontainer/a.b");
    s.registry.put(&format!("{flat}/index.json"), &[], r#"{"versions":["1.0.0","2.0.0"]}"#);
    let registration = format!("{api}/v3/registration5-gz-semver2/a.b/index.json");
    let leaf =
        |v: &str, age| format!(r#"{{"catalogEntry":{{"version":"{v}","published":"{}"}}}}"#, iso(now() - age).replace('Z', "+00:00"));
    let pages = format!(r#"{{"count":1,"items":[{{"count":2,"items":[{},{}]}}]}}"#, leaf("1.0.0", 30 * DAY), leaf("2.0.0", DAY));
    s.registry.put(&registration, &[], pages);
    for (v, age) in [("1.0.0", 30 * DAY), ("2.0.0", DAY)] {
        for path in [format!("{flat}/{v}/a.b.{v}.nupkg"), format!("{api}/packages/a.b.{v}.nupkg"), format!("{cdn}/packages/a.b.{v}.nupkg")]
        {
            s.registry.put(&path, &[("last-modified", http_date(now() - age))], format!("nupkg {v}"));
        }
        s.registry.put(&format!("{cdn}/v3-flatcontainer/a.b/{v}/a.b.{v}.nupkg"), &[("last-modified", http_date(now() - age))], "");
    }
    assert_eq!(get(&s.client, &format!("{flat}/index.json"), &[]).await.2.unwrap(), r#"{"versions":["1.0.0"]}"#);
    let details = String::from_utf8(get(&s.client, &registration, &[]).await.2.unwrap().to_vec()).unwrap();
    assert!(details.contains(r#""version":"1.0.0""#) && !details.contains("2.0.0"), "{details}");
    assert_eq!(get(&s.client, &format!("{flat}/1.0.0/a.b.1.0.0.nupkg"), &[]).await.2.unwrap(), "nupkg 1.0.0");
    for new in
        [format!("{flat}/2.0.0/a.b.2.0.0.nupkg"), format!("{api}/packages/a.b.2.0.0.nupkg"), format!("{cdn}/packages/a.b.2.0.0.nupkg")]
    {
        assert_eq!(get(&s.client, &new, &[]).await.0, StatusCode::FORBIDDEN, "{new}");
    }
    assert_eq!(get(&s.client, &format!("{cdn}/packages/a.b.1.0.0.nupkg"), &[]).await.0, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_dart_packages_are_refused_under_both_names() {
    let s = setup().await;
    let version = |v: &str, age| format!(r#"{{"version":"{v}","published":"{}"}}"#, iso(now() - age));
    let listing = format!(r#"{{"name":"a","versions":[{},{}]}}"#, version("1.0.0", 30 * DAY), version("2.0.0", DAY));
    s.registry.put("pub.dev/api/packages/a", &[], listing);
    s.registry.put("pub.dev/api/archives/a-1.0.0.tar.gz", &[], "tar 1.0.0");
    s.registry.put("pub.dev/api/archives/a-2.0.0.tar.gz", &[], "tar 2.0.0");
    let moved = [("status", "303".to_owned()), ("location", "/api/archives/a-2.0.0.tar.gz".to_owned())];
    s.registry.put("pub.dev/packages/a/versions/2.0.0.tar.gz", &moved, "");
    for host in ["pub.dev", "pub.dartlang.org"] {
        let list = String::from_utf8(get(&s.client, &format!("{host}/api/packages/a"), &[]).await.2.unwrap().to_vec()).unwrap();
        assert!(list.contains("1.0.0") && !list.contains("2.0.0"), "{list}");
        assert_eq!(get(&s.client, &format!("{host}/api/archives/a-1.0.0.tar.gz"), &[]).await.2.unwrap(), "tar 1.0.0");
        for new in [format!("{host}/api/archives/a-2.0.0.tar.gz"), format!("{host}/packages/a/versions/2.0.0.tar.gz")] {
            assert_eq!(get(&s.client, &new, &[]).await.0, StatusCode::FORBIDDEN, "{new}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_r_packages_wait_only_when_asked_to() {
    let s = setup().await;
    let file = |host: &str, v: &str| format!("{host}/src/contrib/a_{v}.tar.gz");
    for host in ["cloud.r-project.org", "cran.rstudio.com"] {
        s.registry.put(&file(host, "2.0"), &[("last-modified", http_date(now() - DAY))], "tar 2.0");
    }
    for host in ["cloud.r-project.org", "cran.rstudio.com"] {
        assert_eq!(get(&s.client, &file(host, "2.0"), &[]).await.2.unwrap(), "tar 2.0", "CRAN has nothing to fall back to");
    }
    s.store.set("wait:cran", 1).unwrap();
    assert_eq!(get(&s.client, &file("cloud.r-project.org", "2.0"), &[]).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_hex_archives_are_refused_and_the_signed_list_is_left_alone() {
    let s = setup().await;
    s.registry.put("repo.hex.pm/packages/a", &[], "signed list");
    for (path, age) in [("tarballs/a-1.0.0", 30 * DAY), ("tarballs/a-2.0.0", DAY), ("repos/hexpm/tarballs/a-2.0.0", DAY)] {
        s.registry.put(&format!("repo.hex.pm/{path}.tar"), &[("last-modified", http_date(now() - age))], "tar");
    }
    assert_eq!(get(&s.client, "repo.hex.pm/packages/a", &[]).await.2.unwrap(), "signed list");
    assert_eq!(get(&s.client, "repo.hex.pm/tarballs/a-1.0.0.tar", &[]).await.0, StatusCode::OK);
    for new in ["repo.hex.pm/tarballs/a-2.0.0.tar", "repo.hex.pm/repos/hexpm/tarballs/a-2.0.0.tar"] {
        assert_eq!(get(&s.client, new, &[]).await.0, StatusCode::FORBIDDEN, "{new}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_haskell_packages_are_refused_on_every_path_and_casa_is_closed() {
    let s = setup().await;
    let host = "hackage.haskell.org";
    for (id, age) in [("a-1.0", 30 * DAY), ("a-2.0", DAY)] {
        let real = format!("/package/{id}/{id}.tar.gz");
        for h in [host, "hackage-content.haskell.org"] {
            s.registry.put(&format!("{h}{real}"), &[("last-modified", http_date(now() - age))], "tar");
        }
        let moved = [("status", "301".to_owned()), ("location", real)];
        s.registry.put(&format!("{host}/package/{id}.tar.gz"), &moved, "");
    }
    assert_eq!(get(&s.client, &format!("{host}/package/a-1.0.tar.gz"), &[]).await.0, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(get(&s.client, &format!("{host}/package/a-1.0/a-1.0.tar.gz"), &[]).await.0, StatusCode::OK);
    for new in ["package/a-2.0.tar.gz", "package/a-2.0/a-2.0.tar.gz"] {
        assert_eq!(get(&s.client, &format!("{host}/{new}"), &[]).await.0, StatusCode::FORBIDDEN, "{new}");
    }
    let content = "hackage-content.haskell.org/package/a-2.0/a-2.0.tar.gz";
    assert_eq!(get(&s.client, content, &[]).await.0, StatusCode::FORBIDDEN);
    s.registry.put("casa.stackage.org/v1/pull", &[], "files");
    // `stack` posts the checksums it wants, and only downloads are looked at otherwise.
    for ask in [Request::post("https://casa.stackage.org/v1/pull"), Request::get("https://casa.stackage.org//v1/pull")] {
        let answer = s.client.send(ask.body(Body::Empty).unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    }
    assert!(events(&s.store).iter().all(|(package, ..)| package == "a"), "stack goes another way, so nobody is told");
}

#[tokio::test(flavor = "multi_thread")]
async fn new_php_versions_are_left_out_of_the_list_that_composer_reads() {
    let s = setup().await;
    let entry = |v: &str, age| format!(r#""version":"{v}","published-time":"{}""#, iso(now() - age).replace('Z', "+00:00"));
    let list = format!(
        r#"{{"minified":"composer/2.0","packages":{{"a/b":[{{"name":"a/b",{}}},{{{}}}]}}}}"#,
        entry("2.0.0", DAY),
        entry("1.0.0", 30 * DAY)
    );
    s.registry.put("repo.packagist.org/p2/a/b.json", &[], list);
    let seen = String::from_utf8(get(&s.client, "repo.packagist.org/p2/a/b.json", &[]).await.2.unwrap().to_vec()).unwrap();
    // The name stood in the entry that was left out, and the next one built on it.
    assert!(seen.contains(r#""name":"a/b""#) && seen.contains("1.0.0") && !seen.contains("2.0.0"), "{seen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn maven_dates_come_from_the_pom() {
    let s = setup().await;
    let base = "repo.maven.apache.org/maven2/org/x/lib";
    let list = |v: &str| {
        format!("<metadata><versioning><latest>2.0</latest><release>2.0</release><versions>{v}</versions></versioning></metadata>")
    };
    s.registry.put(&format!("{base}/maven-metadata.xml"), &[], list("<version>1.0</version><version>2.0</version>"));
    for (v, age) in [("1.0", 30 * DAY), ("2.0", DAY)] {
        for kind in ["pom", "jar"] {
            s.registry.put(&format!("{base}/{v}/lib-{v}.{kind}"), &[("last-modified", http_date(now() - age))], format!("{kind} {v}"));
        }
    }
    let listing = get(&s.client, &format!("{base}/maven-metadata.xml"), &[]).await.2.unwrap();
    assert_eq!(String::from_utf8_lossy(&listing), list("<version>1.0</version>").replace("2.0", "1.0"));
    let sha1 = get(&s.client, &format!("{base}/maven-metadata.xml.sha1"), &[]).await.2.unwrap();
    let expected: String = sha(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, &listing).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(sha1, expected);
    assert_eq!(get(&s.client, &format!("{base}/1.0/lib-1.0.jar"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("{base}/2.0/lib-2.0.jar"), &[]).await.0, StatusCode::FORBIDDEN);
    // Gradle asks several repositories; a miss is an answer, not an event.
    assert_eq!(get(&s.client, &format!("{base}/3.0/lib-3.0.pom"), &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(events(&s.store).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn python_files_have_their_own_dates() {
    let s = setup().await;
    let hex = |d: &[u8]| sha(&aws_lc_rs::digest::SHA256, d).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let file = |name: &str, age: i64| serde_json::json!({"filename": name, "url": format!("https://files.pythonhosted.org/packages/a/{name}"), "hashes": {"sha256": hex(name.as_bytes())}, "upload-time": iso(now() - age)});
    let names = ["my_pkg-1.0.tar.gz", "my_pkg-1.0-py3-none-any.whl"];
    for n in names {
        s.registry.put(&format!("files.pythonhosted.org/packages/a/{n}"), &[], n);
    }
    let doc = serde_json::json!({"name": "my-pkg", "files": [file(names[0], 30 * DAY), file(names[1], DAY)], "versions": ["1.0"]});
    s.registry.put("pypi.org/simple/my-pkg/", &[], doc.to_string());
    let html = get(&s.client, "pypi.org/simple/my-pkg/", &[("accept", "text/html")]).await.2.unwrap();
    assert!(String::from_utf8_lossy(&html).contains(names[0]) && !String::from_utf8_lossy(&html).contains(names[1]));
    assert_eq!(get(&s.client, &format!("files.pythonhosted.org/packages/a/{}", names[0]), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("files.pythonhosted.org/packages/a/{}", names[1]), &[]).await.0, StatusCode::FORBIDDEN);
}

/// Whoever has every file of ours still has nothing that could sign a certificate, for any site.
#[tokio::test]
async fn stolen_files_cannot_imitate_other_sites() {
    let dir = tempfile::tempdir().unwrap();
    // Left by an earlier version.
    for old in ["issuer.key", "issuer.pem"] {
        std::fs::write(dir.path().join(old), "old").unwrap();
    }
    let authority = Authority::open(dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    files.sort();
    assert_eq!(files, ["hosts", "leaves.pem", "root.pem"]);
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join("leaves.pem")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(
        Authority::open(dir.path(), "Guardian Shield", &server::hosts()).unwrap().root_pem,
        authority.root_pem,
        "kept for the next start"
    );
    let leaves = std::fs::read_to_string(dir.path().join("leaves.pem")).unwrap();
    let root = CertificateDer::from_pem_slice(authority.root_pem.as_bytes()).unwrap();
    for host in server::hosts() {
        assert!(accepts(&authority, host).await, "{host}");
    }
    for host in ["example.com", "npmjs.org", "other.npmjs.org", "127.0.0.1"] {
        assert!(!accepts(&authority, host).await, "{host}");
    }
    let certificates: Vec<_> = CertificateDer::pem_slice_iter(leaves.as_bytes()).map(Result::unwrap).collect();
    let keys: Vec<_> = leaves
        .split_inclusive("-----END PRIVATE KEY-----")
        .filter(|k| k.contains("BEGIN PRIVATE KEY"))
        .map(|k| &k[k.find("-----BEGIN PRIVATE KEY").unwrap()..])
        .collect();
    assert_eq!((certificates.len(), keys.len()), (10, 10));
    // The list of names as it stands in a certificate, from its first byte to its last.
    let names: Vec<u8> = server::hosts().iter().flat_map(|h| [&[0x82, h.len() as u8], h.as_bytes()].concat()).collect();
    let exactly = [&[0x30, 0x82], &(names.len() as u16).to_be_bytes()[..], &names].concat();
    for (certificate, key) in certificates.iter().zip(keys) {
        assert_eq!(certificate.windows(exactly.len()).filter(|w| *w == exactly).count(), 1, "the registries, and nothing else");
        for host in ["example.com", NPM] {
            let signer = rcgen::Issuer::from_ca_cert_der(certificate, rcgen::KeyPair::from_pem(key).unwrap()).unwrap();
            let own = rcgen::KeyPair::generate().unwrap();
            let forged = rcgen::CertificateParams::new(vec![host.to_owned()]).unwrap().signed_by(&own, &signer).unwrap();
            let chain = vec![forged.der().clone(), certificate.clone(), root.clone()];
            let tls = ServerConfig::builder_with_provider(provider::default_provider().into())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth();
            let tls = tls.with_single_cert(chain, PrivateKeyDer::try_from(own.serialize_der()).unwrap()).unwrap();
            let forged = Authority { root_pem: authority.root_pem.clone(), server: tls.into(), keys: Vec::new() };
            assert!(!accepts(&forged, host).await, "{host}");
        }
    }
}

/// Moves an npm package that `npm` made to the mirror, with links and dates as a mirror would have them.
fn move_to_mirror(r: &Registry, name: &str, versions: &[&str], copied: i64) {
    let (mut headers, doc) = r.files.lock().unwrap().remove(&format!("{NPM}/{name}")).unwrap();
    headers.push(("private", "1".into()));
    let mut doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
    for v in versions {
        let path = format!("{name}/-/{name}-{v}.tgz");
        let (_, file) = r.files.lock().unwrap().remove(&format!("{NPM}/{path}")).unwrap();
        // Kept in a storage service, as many mirrors do.
        r.put(&format!("{MIRROR}/npm/{path}"), &[("private", "1".into())], "");
        r.put(&format!("{STORAGE}/{path}"), &[], file);
        doc["versions"][v]["dist"]["tarball"] = format!("https://{MIRROR}/npm/{path}").into();
        doc["time"][v] = iso(copied).into();
    }
    r.put(&format!("{MIRROR}/npm/{name}"), &headers, doc.to_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mirror_answers_in_place_of_the_registry() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("2.0.0", DAY)], &[]);
    let public = s.registry.files.lock().unwrap().get(&format!("{NPM}/a")).cloned().unwrap();
    move_to_mirror(&s.registry, "a", &["1.0.0", "2.0.0"], now() - 3600);
    // Both were copied an hour ago. The public registry knows better.
    s.registry.put(&format!("{NPM}/a"), &public.0, public.1);
    s.engine.set_mirror(NPM, Some(Mirror::new(&format!("https://{MIRROR}/npm/"), Some("Bearer mirror")).unwrap())).unwrap();

    let doc = get(&s.client, &format!("{NPM}/a"), &[SHORT, ("authorization", "Bearer public")]).await.2.unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
    assert_eq!(doc["versions"].as_object().unwrap().keys().collect::<Vec<_>>(), ["1.0.0"]);
    assert_eq!(doc["versions"]["1.0.0"]["dist"]["tarball"], format!("https://{NPM}/a/-/a-1.0.0.tgz"), "lockfiles stay the same");
    let asked = s.registry.asked();
    assert!(asked.iter().filter(|a| a.contains(MIRROR)).all(|a| a.ends_with("+token")), "{asked:?}");
    assert!(asked.iter().filter(|a| a.contains(NPM)).all(|a| !a.contains("token")), "{asked:?}");

    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-2.0.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
    s.store.flush();
    assert_eq!(
        s.store.query("SELECT COUNT(*) FROM listing WHERE key LIKE ?", [format!("https://{MIRROR}/%")], |r| r.get::<_, i64>(0)).unwrap(),
        [2]
    );

    s.engine.set_mirror(NPM, None).unwrap();
    s.registry.asked();
    get(&s.client, &format!("{NPM}/a"), &[SHORT]).await;
    assert!(s.registry.asked().iter().all(|a| !a.contains(MIRROR)));
    assert!(s.engine.set_mirror("example.com", None).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_mirror_can_be_tried() {
    let s = setup().await;
    let mirror = |login| s.engine.set_mirror(NPM, Some(Mirror::new(&format!("https://{MIRROR}/npm"), login).unwrap())).unwrap();
    assert!(s.engine.try_mirror(NPM).await.is_ok(), "nothing to try");
    mirror(None);
    assert!(s.engine.try_mirror(NPM).await.is_ok(), "no page at its address is fine");
    s.registry.put(&format!("{MIRROR}/npm/"), &[("login", "1".into())], "");
    assert!(s.engine.try_mirror(NPM).await.unwrap_err().to_string().contains("refused access (401"));
    mirror(Some("Bearer mirror"));
    assert!(s.engine.try_mirror(NPM).await.is_ok());
    s.registry.down.store(true, Ordering::Relaxed);
    assert!(s.engine.try_mirror(NPM).await.unwrap_err().to_string().contains("503"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mirror_token_goes_to_the_mirror_only() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    move_to_mirror(&s.registry, "a", &["1.0.0"], now() - 20 * DAY);
    s.registry.moved.lock().unwrap().insert(format!("{MIRROR}/npm/a/-/a-1.0.0.tgz"), format!("https://{STORAGE}/a/-/a-1.0.0.tgz"));
    s.engine.set_mirror(NPM, Some(Mirror::new(&format!("https://{MIRROR}/npm"), Some("Bearer mirror")).unwrap())).unwrap();
    let (status, headers, body) =
        get(&s.client, &format!("{NPM}/a/-/a-1.0.0.tgz"), &[("authorization", "Bearer public"), ("cookie", "x")]).await;
    assert_eq!((status, body.unwrap().as_ref()), (StatusCode::OK, &b"a@1.0.0"[..]));
    assert!(!headers.contains_key("location"));
    let asked = s.registry.asked();
    assert!(
        asked.contains(&format!("GET {MIRROR}/npm/a/-/a-1.0.0.tgz +token")) && asked.contains(&format!("GET {STORAGE}/a/-/a-1.0.0.tgz")),
        "{asked:?}"
    );
    assert!(asked.iter().all(|a| !a.contains(NPM)), "old enough, so nobody else is asked: {asked:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn internal_packages_stay_internal_once_trusted() {
    let s = setup().await;
    let (path, other) = ("com/acme/lib", "com/other/lib");
    for p in [path, other] {
        s.registry.put(&format!("{MIRROR}/maven/{p}/1.0/lib-1.0.pom"), &[("last-modified", http_date(now() - 60))], "pom");
    }
    s.engine.set_mirror("repo.maven.apache.org", Some(Mirror::new(&format!("https://{MIRROR}/maven"), None).unwrap())).unwrap();
    s.store.trust("maven", "com.acme.*").unwrap();
    // The second host of Maven Central uses the same mirror.
    assert_eq!(get(&s.client, &format!("repo1.maven.org/maven2/{path}/1.0/lib-1.0.pom"), &[]).await.0, StatusCode::OK);
    assert!(s.registry.asked().iter().all(|a| a.contains(MIRROR)), "the name is not sent to Maven Central");
    assert_eq!(get(&s.client, &format!("repo.maven.apache.org/maven2/{other}/1.0/lib-1.0.pom"), &[]).await.0, StatusCode::FORBIDDEN);
    s.registry.put(
        &format!("repo.maven.apache.org/maven2/{other}/2.0/lib-2.0.pom"),
        &[("last-modified", http_date(now() - 90 * DAY))],
        "pom",
    );
    s.registry.put(&format!("{MIRROR}/maven/{other}/2.0/lib-2.0.pom"), &[("last-modified", http_date(now() - 60))], "pom");
    assert_eq!(get(&s.client, &format!("repo.maven.apache.org/maven2/{other}/2.0/lib-2.0.pom"), &[]).await.0, StatusCode::OK);
    // The mirror is gone: refused, never quietly fetched from the public registry.
    s.registry.asked();
    s.registry.files.lock().unwrap().retain(|k, _| !k.starts_with(MIRROR));
    assert_eq!(get(&s.client, &format!("repo.maven.apache.org/maven2/{other}/2.0/lib-2.0.pom"), &[]).await.0, StatusCode::NOT_FOUND);
    assert!(s.registry.asked().iter().all(|a| a.contains(MIRROR)));
    s.registry.down.store(true, Ordering::Relaxed);
    assert!(get(&s.client, &format!("repo.maven.apache.org/maven2/{other}/2.0/lib-2.0.pom"), &[]).await.0.is_server_error());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cargo_mirror_tells_where_its_crates_are() {
    let s = setup().await;
    let hex = |d: &[u8]| sha(&aws_lc_rs::digest::SHA256, d).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let line = |v: &str, age: i64| {
        format!("{}\n", serde_json::json!({"name": "Demo", "vers": v, "cksum": hex(v.as_bytes()), "pubtime": iso(now() - age)}))
    };
    let old = line("1.0.0", 30 * DAY);
    s.registry.put(&format!("{MIRROR}/cargo/de/mo/demo"), &[], old.clone() + &line("1.1.0", DAY));
    s.registry.put(&format!("{MIRROR}/files/de/mo/Demo/1.0.0"), &[], "1.0.0");
    s.registry.put(&format!("{MIRROR}/plain/Demo/1.0.0/download"), &[], "1.0.0");
    s.engine.set_mirror("index.crates.io", Some(Mirror::new(&format!("https://{MIRROR}/cargo"), None).unwrap())).unwrap();
    let config = get(&s.client, "index.crates.io/config.json", &[]).await.2.unwrap();
    assert!(String::from_utf8_lossy(&config).contains("https://static.crates.io/crates"));
    for dl in ["files/{lowerprefix}/{crate}/{version}", "plain"] {
        s.registry.put(
            &format!("{MIRROR}/cargo/config.json"),
            &[],
            serde_json::json!({"dl": format!("https://{MIRROR}/{dl}")}).to_string(),
        );
        s.store.flush();
        s.store.refresh_listing(&format!("https://{MIRROR}/cargo/config.json|*/*"), 0, 0);
        s.store.flush();
        assert_eq!(get(&s.client, "static.crates.io/crates/Demo/Demo-1.0.0.crate", &[]).await.2.unwrap(), "1.0.0", "{dl}");
    }
    assert_eq!(get(&s.client, "static.crates.io/crates/Demo/Demo-1.1.0.crate", &[]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&s.client, "index.crates.io/de/mo/demo", &[]).await.2.unwrap(), old.as_bytes());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_python_mirror_may_speak_only_html() {
    let s = setup().await;
    let hex = |d: &[u8]| sha(&aws_lc_rs::digest::SHA256, d).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (old, new, own) = ("my_pkg-1.0-py3-none-any.whl", "my_pkg-2.0.tar.gz", format!("aa/bb/{}", "c".repeat(60)));
    let html = format!(
        "<html><body><a href=\"../../files/{old}#sha256={}\" data-requires-python=\"&gt;=3.8\">{old}</a><br/>\n<a href=\"/x/packages/{own}/{new}#sha256={}\">{new}</a></body></html>",
        hex(old.as_bytes()),
        hex(new.as_bytes())
    );
    s.registry.put(&format!("{MIRROR}/py/simple/my-pkg/"), &[], html);
    s.registry.put(&format!("{MIRROR}/py/files/{old}"), &[], old);
    s.registry.put(&format!("{MIRROR}/x/packages/{own}/{new}"), &[], new);
    // HTML has no dates, so the public registry tells them.
    let file = |name: &str, age: i64| serde_json::json!({"filename": name, "url": "", "hashes": {}, "upload-time": iso(now() - age)});
    s.registry.put(
        "pypi.org/simple/my-pkg/",
        &[],
        serde_json::json!({"name": "my-pkg", "files": [file(old, 30 * DAY), file(new, 20 * DAY)]}).to_string(),
    );
    s.engine.set_mirror("pypi.org", Some(Mirror::new(&format!("https://{MIRROR}/py/simple"), None).unwrap())).unwrap();
    let doc = get(&s.client, "pypi.org/simple/my-pkg/", &[("accept", "application/vnd.pypi.simple.v1+json")]).await.2.unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
    assert_eq!(doc["files"][0]["url"], format!("https://files.pythonhosted.org/packages/py3/m/my_pkg/{old}"));
    assert_eq!(doc["files"][0]["requires-python"], ">=3.8");
    assert_eq!(doc["files"][1]["url"], format!("https://files.pythonhosted.org/packages/{own}/{new}"));
    for i in 0..2 {
        let f = &doc["files"][i];
        let url = f["url"].as_str().unwrap().strip_prefix("https://").unwrap().to_owned();
        assert_eq!(get(&s.client, &url, &[]).await.2.unwrap(), f["filename"].as_str().unwrap());
    }
    assert_eq!(get(&s.client, "files.pythonhosted.org/packages/source/m/my_pkg/my_pkg-9.0.tar.gz", &[]).await.0, StatusCode::NOT_FOUND);
}

/// Recorded traffic cannot be read later with a quantum computer. Certificates are a separate matter: they only have to
/// hold at the moment of the connection.
#[test]
fn connections_prefer_post_quantum_key_exchange() {
    let first = provider::default_provider().kx_groups[0].name();
    assert_eq!(first, rustls::NamedGroup::X25519MLKEM768);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_health_check_is_answered_here() {
    let s = setup().await;
    let (status, _, body) = get(&s.client, &format!("{NPM}{}", guardian_proxy::engine::HEALTH), &[]).await;
    assert_eq!((status, body.unwrap()), (StatusCode::OK, Bytes::from(guardian_proxy::engine::HEALTHY)));
    assert_eq!(s.registry.asked(), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_rejects_the_certificate_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
    let authority = Authority::open(dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    let stranger = Upstream::fixed(RootCertStore::empty(), HashMap::new()).unwrap();
    let server = server::Server::new(Engine::new(store, stranger), &authority);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Upstream::fixed(RootCertStore::empty(), HashMap::from([(NPM.to_owned(), listener.local_addr().unwrap())])).unwrap();
    let ask = tokio::spawn(async move { get(&client, &format!("{NPM}/a"), &[]).await.0 });
    let (tcp, _) = listener.accept().await.unwrap();
    let error = server.registry(tcp, NPM, Arc::new(Unknown)).await.unwrap_err();
    assert!(server::rejected(&*error), "{error}");
    assert_eq!(ask.await.unwrap(), StatusCode::BAD_GATEWAY);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_hanging_up_on_the_certificate_counts_as_rejected() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
    let authority = Authority::open(dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    let server = server::Server::new(Engine::new(store, Upstream::fixed(RootCertStore::empty(), HashMap::new()).unwrap()), &authority);
    for accepts in [false, true] {
        let config =
            rustls::ClientConfig::builder_with_provider(provider::default_provider().into()).with_safe_default_protocol_versions().unwrap();
        let config = config.with_root_certificates(trust(&authority.root_pem)).with_no_client_auth();
        let (near, far) = tokio::io::duplex(1 << 16);
        let server = server.clone();
        let result = tokio::spawn(async move { server.registry(far, NPM, Arc::new(Unknown)).await });
        if accepts {
            let tls = tokio_rustls::TlsConnector::from(Arc::new(config)).connect(NPM.try_into().unwrap(), near).await.unwrap();
            // Gone without a goodbye, as many tools do.
            drop(tls);
        } else {
            let mut near = near;
            let mut hello = rustls::ClientConnection::new(Arc::new(config), NPM.try_into().unwrap()).unwrap();
            let mut out = Vec::new();
            hello.write_tls(&mut out).unwrap();
            near.write_all(&out).await.unwrap();
            assert!(near.read(&mut [0; 4096]).await.unwrap() > 0);
        }
        let rejected = result.await.unwrap().is_err_and(|e| server::rejected(&*e));
        assert_eq!(rejected, !accepts);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_version_left_out_of_a_listing_can_be_seen_but_does_not_ask_for_attention() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY), ("2.0.0-beta.1", DAY)], &[]);
    npm(&s.registry, "b", &[("1.9.0", DAY), ("2.0.0", 30 * DAY)], &[]);
    npm(&s.registry, "c", &[("1.0.0", 30 * DAY)], &[]);
    for name in ["a", "a", "b", "c"] {
        get(&s.client, &format!("{NPM}/{name}"), &[SHORT]).await;
    }
    let seen = |s: &Setup| s.store.waiting(now()).unwrap().into_iter().map(|w| (w.package, w.version, w.asked)).collect::<Vec<_>>();
    assert_eq!(seen(&s), [("a".into(), "1.1.0".into(), false)], "no preview, no older branch");
    assert_eq!(events(&s.store).len(), 0, "a listing is not a download");
    get(&s.client, &format!("{NPM}/a/-/a-1.1.0.tgz"), &[]).await;
    assert_eq!(seen(&s), [("a".into(), "1.1.0".into(), true)]);
    let w = s.store.waiting(now()).unwrap().remove(0);
    assert!((w.allowed_at.unwrap() - now() - 6 * DAY).abs() < 5, "{w:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_checked_while_a_person_turned_protection_off() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY)], &[]);
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.0"]}]}"#,
        )
        .unwrap()])
        .unwrap();
    let both = [format!("{NPM}/a/-/a-1.0.0.tgz"), format!("{NPM}/a/-/a-1.1.0.tgz")];
    for (off, status) in [(0, StatusCode::FORBIDDEN), (1, StatusCode::OK), (0, StatusCode::FORBIDDEN)] {
        s.store.set("off", off).unwrap();
        for url in &both {
            assert_eq!(get(&s.client, url, &[]).await.0, status, "off={off} {url}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_wait_new_versions_pass_but_malware_does_not() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", 60), ("1.2.0", 60)], &[]);
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.2.0"]}]}"#,
        )
        .unwrap()])
        .unwrap();
    s.store.set("min_age", 0).unwrap();
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.1.0.tgz"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.2.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
    assert!(s.store.waiting(now()).unwrap().is_empty());
}

/// A client for a server with repositories that a person added.
async fn added(s: &Setup, list: &[(&str, &str, bool)]) -> Upstream {
    let public = Authority::open(s.dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    let authority = Authority::open(&s.dir.path().join("own"), "Own", &[MIRROR]).unwrap();
    let all = list.iter().map(|(eco, path, waits)| Own {
        ecosystem: (*eco).into(),
        address: guardian_registry::Address::parse(&format!("https://{MIRROR}/{path}")).unwrap(),
        waits: *waits,
    });
    let server = server::Server::new(s.engine.clone(), &public);
    server.add(all.collect(), Some(&authority));
    assert!(server.checks(MIRROR) && server.checks(NPM) && !server.checks(STORAGE));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let server = server.clone();
            tokio::spawn(async move { server.registry(tcp, MIRROR, Arc::new(Unknown)).await });
        }
    });
    Upstream::fixed(trust(&authority.root_pem), [(MIRROR.to_owned(), address)].into()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn added_repositories_are_checked_like_the_public_ones() {
    let s = setup().await;
    let client = added(
        &s,
        &[("npm", "npm", true), ("maven", "maven", true), ("cargo", "cargo", true), ("pypi", "py/simple", true), ("npm", "own", false)],
    )
    .await;
    let file = |name: &str, v: &str| format!("{MIRROR}/{name}-{v}.tgz");
    let doc = |repo: &str, name: &str, versions: &[(&str, i64)], login: bool| {
        let headers = if login { vec![("login", String::new())] } else { vec![] };
        let (mut time, mut all) = (serde_json::json!({}), serde_json::json!({}));
        for (v, age) in versions {
            let content = format!("{repo} {name}@{v}");
            time[*v] = iso(now() - age).into();
            // With a signature of a key that npm does not have.
            all[*v] = serde_json::json!({"name": name, "dist": {"tarball": format!("https://{}", file(&format!("{repo}/{name}/-/{name}"), v)),
                "integrity": format!("sha512-{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, sha(&aws_lc_rs::digest::SHA512, content.as_bytes()))),
                "signatures": [{"keyid": "SHA256:theirs", "sig": "AAAA"}]}});
            s.registry.put(&file(&format!("{repo}/{name}/-/{name}"), v), &headers, content);
        }
        s.registry.put(
            &format!("{MIRROR}/{repo}/{name}"),
            &headers,
            serde_json::json!({"name": name, "dist-tags": {"latest": versions.last().unwrap().0}, "versions": all, "time": time})
                .to_string(),
        );
    };

    // The same name and version as in the public registry, with other content. Neither may be taken for the other.
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    doc("npm", "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY)], false);
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.0.0.tgz"), &[]).await.2.unwrap(), "a@1.0.0");
    assert_eq!(get(&client, &file("npm/a/-/a", "1.0.0"), &[]).await.2.unwrap(), "npm a@1.0.0");
    assert_eq!(get(&client, &file("npm/a/-/a", "1.1.0"), &[]).await.0, StatusCode::FORBIDDEN);
    let listing = String::from_utf8_lossy(&get(&client, &format!("{MIRROR}/npm/a"), &[SHORT]).await.2.unwrap()).into_owned();
    assert!(listing.contains(&format!("https://{MIRROR}/npm/a/-/a-1.0.0.tgz")) && !listing.contains("1.1.0"), "{listing}");

    // Without the wait, but malware stays out.
    doc("own", "b", &[("1.0.0", 60), ("1.0.1", 60)], false);
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"npm","name":"b"},"versions":["1.0.1"]}]}"#,
        )
        .unwrap()])
        .unwrap();
    assert_eq!(get(&client, &file("own/b/-/b", "1.0.0"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&client, &file("own/b/-/b", "1.0.1"), &[]).await.0, StatusCode::FORBIDDEN);

    // The login of the tool goes to this server and opens nothing for others.
    doc("npm", "c", &[("1.0.0", 30 * DAY)], true);
    s.registry.asked();
    let login = [("authorization", "Bearer x")];
    assert_eq!(get(&client, &format!("{MIRROR}/npm/c"), &login).await.0, StatusCode::OK);
    assert_eq!(get(&client, &format!("{MIRROR}/npm/c"), &login).await.0, StatusCode::OK);
    assert_eq!(s.registry.asked(), [format!("GET {MIRROR}/npm/c +token")], "asked once, and kept");
    assert_eq!(get(&client, &format!("{MIRROR}/npm/c"), &[]).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&client, &file("npm/c/-/c", "1.0.0"), &login).await.2.unwrap(), "npm c@1.0.0");
    assert_eq!(get(&client, &file("npm/c/-/c", "1.0.0"), &[]).await.0, StatusCode::UNAUTHORIZED);

    // Maven, with the date from the server.
    for (v, age) in [("1.0", 30 * DAY), ("2.0", 60)] {
        s.registry.put(&format!("{MIRROR}/maven/com/x/lib/{v}/lib-{v}.pom"), &[("last-modified", http_date(now() - age))], "pom");
        s.registry.put(&format!("{MIRROR}/maven/com/x/lib/{v}/lib-{v}.jar"), &[], "jar");
    }
    assert_eq!(get(&client, &format!("{MIRROR}/maven/com/x/lib/1.0/lib-1.0.jar"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&client, &format!("{MIRROR}/maven/com/x/lib/2.0/lib-2.0.jar"), &[]).await.0, StatusCode::FORBIDDEN);

    // Listings without dates: the file itself tells, or nobody does.
    let hex = |data: &[u8]| sha(&aws_lc_rs::digest::SHA256, data).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let line = |v: &str| format!("{}\n", serde_json::json!({"name": "demo", "vers": v, "cksum": hex(v.as_bytes())}));
    s.registry.put(&format!("{MIRROR}/cargo/de/mo/demo"), &[], line("1.0.0") + &line("1.1.0") + &line("1.2.0"));
    for (v, headers) in [
        ("1.0.0", vec![("last-modified", http_date(now() - 30 * DAY))]),
        ("1.1.0", vec![("last-modified", http_date(now() - 60))]),
        ("1.2.0", vec![]),
    ] {
        s.registry.put(&format!("{MIRROR}/dl/demo/{v}/download"), &headers, v.to_owned());
    }
    for (v, status) in [("1.0.0", StatusCode::OK), ("1.1.0", StatusCode::FORBIDDEN), ("1.2.0", StatusCode::FORBIDDEN)] {
        assert_eq!(get(&client, &format!("{MIRROR}/dl/demo/{v}/download"), &[]).await.0, status, "{v}");
    }
    let wheel = "../../files/d-1.0-py3-none-any.whl";
    s.registry.put(
        &format!("{MIRROR}/py/simple/d/"),
        &[],
        format!("<a href=\"{wheel}#sha256={}\">d-1.0-py3-none-any.whl</a>", hex(b"wheel")),
    );
    s.registry.put(&format!("{MIRROR}/py/files/d-1.0-py3-none-any.whl"), &[("last-modified", http_date(now() - 30 * DAY))], "wheel");
    let (_, headers, body) = get(&client, &format!("{MIRROR}/py/simple/d/"), &[]).await;
    assert!(headers["content-type"].to_str().unwrap().starts_with("text/html") && String::from_utf8_lossy(&body.unwrap()).contains(wheel));
    assert_eq!(get(&client, &format!("{MIRROR}/py/files/d-1.0-py3-none-any.whl"), &[]).await.2.unwrap(), "wheel");
    s.registry.put(&format!("{MIRROR}/py/files/d-1.0-py3-none-any.whl"), &[("last-modified", http_date(now() - 30 * DAY))], "other");
    assert_eq!(get(&client, &format!("{MIRROR}/py/files/d-1.0-py3-none-any.whl"), &[]).await.2, None, "the checksum counts here too");

    // Other pages of the server are none of our business.
    s.registry.put(&format!("{MIRROR}/ui/index.html"), &[], "page");
    assert_eq!(get(&client, &format!("{MIRROR}/ui/index.html"), &[]).await.2.unwrap(), "page");
}

#[tokio::test(flavor = "multi_thread")]
async fn strict_mode_wants_a_signature() {
    let s = setup().await;
    let url = format!("{NPM}/a/-/a-1.0.0.tgz");
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    assert_eq!(get(&s.client, &url, &[]).await.0, StatusCode::OK, "nobody asked for signatures");
    s.store.set_for_all("signed", 1).unwrap();
    let (status, _, body) = get(&s.client, &url, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "also for a file that was fine before");
    assert!(String::from_utf8_lossy(&body.unwrap()).contains("no signature"));
    let waiting = s.store.waiting(now()).unwrap();
    assert_eq!((waiting.len(), waiting[0].why.as_str(), waiting[0].allowed_at), (1, "unsigned", None));
    s.store
        .approve(&Approval {
            eco: Some("npm".into()),
            package: Some("a".into()),
            version: Some("1.0.0".into()),
            expires: None,
            published: None,
        })
        .unwrap();
    assert_eq!(get(&s.client, &url, &[]).await.0, StatusCode::OK);
    assert!(s.store.waiting(now()).unwrap().is_empty());
}

fn signed(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../guardian-pgp/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

const CENTRAL: &str = "repo.maven.apache.org/maven2/org/x/lib";

/// A version of a Maven package whose files are all the same, signed with the key of that name.
fn maven(r: &Registry, v: &str, key: Option<&str>, content: &[u8]) {
    let base = format!("{CENTRAL}/{v}/lib-{v}");
    r.put(&format!("{base}.pom"), &[("last-modified", http_date(now() - 30 * DAY))], content.to_vec());
    r.put(&format!("{base}.jar"), &[], content.to_vec());
    if let Some(key) = key {
        r.put(&format!("{base}.jar.asc"), &[], signed(&format!("{key}.sig.asc")));
    }
}

/// Puts a key on the second server only.
fn publish(r: &Registry) {
    r.put(
        &format!("{}/pks/lookup", KEYS[1]),
        &[],
        ["ed25519", "rsa2048", "nistp256", "revoked", "sha1new", "rsa1024", "dsa1024"].map(|k| signed(&format!("{k}.key.asc"))).concat(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_publisher_keeps_its_key() {
    let s = setup().await;
    let good = signed("data.bin");
    publish(&s.registry);
    for (v, key) in [("1.0", Some("ed25519")), ("1.1", Some("ed25519")), ("1.2", Some("rsa2048")), ("1.3", None), ("1.4", Some("revoked"))]
    {
        maven(&s.registry, v, key, &good);
    }
    maven(&s.registry, "2.0", Some("ed25519"), b"something else");
    let jar = |v: &str| format!("{CENTRAL}/{v}/lib-{v}.jar");
    let approve = |v: &str| {
        s.store
            .approve(&Approval {
                eco: Some("maven".into()),
                package: Some("org.x:lib".into()),
                version: Some(v.into()),
                expires: None,
                published: None,
            })
            .unwrap()
    };
    // Without the setting nobody asks for signatures.
    assert_eq!(get(&s.client, &jar("1.3"), &[]).await.0, StatusCode::OK);
    assert!(!s.registry.asked().iter().any(|a| a.contains(".asc") || a.contains(KEYS[1])));

    s.store.set("signed:maven", 1).unwrap();
    // A part cannot be checked, so the whole file comes.
    let (status, _, body) = get(&s.client, &jar("1.0"), &[("range", "bytes=3-5")]).await;
    assert_eq!((status, body.as_deref()), (StatusCode::OK, Some(&good[..])));
    s.store.flush();
    s.registry.asked();
    assert_eq!(get(&s.client, &jar("1.1"), &[]).await.2.as_deref(), Some(&good[..]));
    assert!(!s.registry.asked().iter().any(|a| KEYS.iter().any(|k| a.contains(k))), "the key is known");
    s.store.flush();
    assert_eq!(get(&s.client, &jar("1.1"), &[]).await.0, StatusCode::OK);
    assert!(!s.registry.asked().iter().any(|a| a.contains(".asc")), "the file is known");

    // Another key, no signature, and a key that was taken back.
    assert_eq!(get(&s.client, &jar("1.2"), &[]).await.0, StatusCode::FORBIDDEN);
    assert_eq!(get(&s.client, &jar("1.3"), &[]).await.0, StatusCode::FORBIDDEN);
    let revoked = get(&s.client, &jar("1.4"), &[]).await;
    assert!(revoked.0 == StatusCode::FORBIDDEN || revoked.2.is_none());
    s.store.flush();
    let mut why: Vec<_> = s.store.waiting(now()).unwrap().into_iter().map(|w| (w.version, w.why)).collect();
    why.sort();
    assert_eq!(why[..2], [("1.2".to_owned(), "other-signer".to_owned()), ("1.3".to_owned(), "unsigned".to_owned())]);
    approve("1.2");
    assert_eq!(get(&s.client, &jar("1.2"), &[]).await.2.as_deref(), Some(&good[..]));
    s.store.flush();
    let signers = |who: &str| s.store.signers("maven", who).unwrap().len();
    assert_eq!((signers("org.x:lib"), signers("org.x:*")), (2, 1), "the new key is known for this package only");
    approve("1.4");
    assert_eq!(get(&s.client, &jar("1.4"), &[]).await.2.as_deref(), Some(&good[..]));

    // A file that was changed after it was signed never arrives, whoever allows it.
    approve("2.0");
    assert_eq!(get(&s.client, &jar("2.0"), &[]).await.2, None);
    assert_eq!(events(&s.store).last().unwrap().2, "bad-signature");

    s.store.rule("unsigned", "maven", "org.x:lib", true).unwrap();
    assert_eq!(get(&s.client, &jar("1.3"), &[]).await.0, StatusCode::OK);
    s.store.rule("deny", "maven", "org.x:*", true).unwrap();
    assert_eq!(get(&s.client, &jar("1.0"), &[]).await.0, StatusCode::FORBIDDEN);
}

/// A key without the statement that it was revoked, as a server gives it that never heard of that.
fn unaware(name: &str) -> Vec<u8> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let armored = String::from_utf8(signed(name)).unwrap();
    let text: String = armored.split_once("\n\n").unwrap().1.lines().take_while(|l| !l.starts_with(['=', '-'])).collect();
    let all = STANDARD.decode(text).unwrap();
    let (mut rest, mut kept, mut dropped) = (&all[..], Vec::new(), 0);
    while !rest.is_empty() {
        let (tag, head, len) = if rest[0] & 0x40 != 0 {
            match rest[1] {
                n @ 0..192 => (rest[0] & 0x3f, 2, n as usize),
                n => (rest[0] & 0x3f, 3, ((n as usize - 192) << 8) + rest[2] as usize + 192),
            }
        } else {
            let tag = (rest[0] >> 2) & 15;
            if rest[0] & 3 == 0 { (tag, 2, rest[1] as usize) } else { (tag, 3, usize::from(rest[1]) << 8 | usize::from(rest[2])) }
        };
        // Version 4, type 0x20.
        if tag == 2 && rest[head + 1] == 0x20 {
            dropped += 1;
        } else {
            kept.extend_from_slice(&rest[..head + len]);
        }
        rest = &rest[head + len..];
    }
    assert_eq!(dropped, 1);
    kept
}

#[tokio::test(flavor = "multi_thread")]
async fn one_server_knows_what_the_other_does_not() {
    let id = guardian_pgp::Signature::parse(&signed("revoked.sig.asc")).unwrap()[0].issuer_fingerprint().unwrap().to_string();
    for (told, fine) in [(false, true), (true, false)] {
        let s = setup().await;
        s.store.set("signed:maven", 1).unwrap();
        maven(&s.registry, "1.0", Some("revoked"), &signed("data.bin"));
        s.registry.put(&format!("{}/vks/v1/by-fingerprint/{id}", KEYS[0]), &[], unaware("revoked.key.asc"));
        if told {
            s.registry.put(&format!("{}/pks/lookup", KEYS[1]), &[], signed("revoked.key.asc"));
        }
        let (status, _, body) = get(&s.client, &format!("{CENTRAL}/1.0/lib-1.0.jar"), &[]).await;
        assert_eq!(status == StatusCode::OK && body.is_some(), fine, "told: {told}");
    }
}

/// SHA-1 and short keys: refused where a signature is needed, unless the person says that they count.
#[tokio::test(flavor = "multi_thread")]
async fn old_signatures_count_only_when_asked_for() {
    for key in ["sha1new", "rsa1024", "dsa1024"] {
        let s = setup().await;
        let good = signed("data.bin");
        publish(&s.registry);
        maven(&s.registry, "1.0", Some(key), &good);
        maven(&s.registry, "2.0", Some(key), b"something else");
        s.store.set("signed:maven", 1).unwrap();
        let jar = |v: &str| format!("{CENTRAL}/{v}/lib-{v}.jar");
        let signers = || s.store.signers("maven", "org.x:lib").unwrap().len();

        assert_eq!(get(&s.client, &jar("1.0"), &[]).await.0, StatusCode::FORBIDDEN, "{key}");
        s.store.flush();
        assert_eq!(s.store.waiting(now()).unwrap()[0].why, "unsigned", "{key}");

        // Where no signature is needed the file comes. A wrong one is still noticed, and the key is not learned.
        s.store.rule("unsigned", "maven", "org.x:lib", true).unwrap();
        assert_eq!(get(&s.client, &jar("1.0"), &[]).await.2.as_deref(), Some(&good[..]), "{key}");
        assert_eq!(get(&s.client, &jar("2.0"), &[]).await.2, None, "{key}");
        s.store.flush();
        assert_eq!(signers(), 0, "{key}");

        s.store.rule("unsigned", "maven", "org.x:lib", false).unwrap();
        s.store.set("old_signatures", 1).unwrap();
        assert_eq!(get(&s.client, &jar("1.0"), &[]).await.2.as_deref(), Some(&good[..]), "{key}");
        s.store.flush();
        assert_eq!(signers(), 1, "{key}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_package_brings_no_key_for_the_others() {
    let s = setup().await;
    let good = signed("data.bin");
    publish(&s.registry);
    s.store.set("signed:maven", 1).unwrap();
    maven(&s.registry, "1.0", Some("ed25519"), &good);
    maven(&s.registry, "1.1", Some("nistp256"), &good);
    let helper = "repo.maven.apache.org/maven2/org/x/helper/1.0/helper-1.0";
    s.registry.put(&format!("{helper}.pom"), &[("last-modified", http_date(now() - 30 * DAY))], good.clone());
    s.registry.put(&format!("{helper}.jar"), &[], good.clone());
    s.registry.put(&format!("{helper}.jar.asc"), &[], signed("nistp256.sig.asc"));
    let fetch = async |url: String| {
        let r = get(&s.client, &url, &[]).await;
        s.store.flush();
        r
    };
    let jar = |v: &str| format!("{CENTRAL}/{v}/lib-{v}.jar");
    assert_eq!(fetch(jar("1.0")).await.0, StatusCode::OK);
    assert_eq!(fetch(format!("{helper}.jar")).await.0, StatusCode::OK);
    assert_eq!(fetch(jar("1.1")).await.0, StatusCode::FORBIDDEN);
    // A rule for all versions lets it through, but nobody looked at the key.
    s.store.rule("unsigned", "maven", "org.x:lib", true).unwrap();
    assert_eq!(fetch(jar("1.1")).await.2.as_deref(), Some(&good[..]));
    s.store.rule("unsigned", "maven", "org.x:lib", false).unwrap();
    assert_eq!(fetch(jar("1.1")).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_key_can_be_the_first() {
    let s = setup().await;
    let good = signed("data.bin");
    publish(&s.registry);
    s.store.set("signed:maven", 1).unwrap();
    for (v, key) in [("1.0", "ed25519"), ("1.1", "nistp256"), ("1.2", "rsa2048")] {
        maven(&s.registry, v, Some(key), &good);
    }
    let jar = |v: &str| format!("{CENTRAL}/{v}/lib-{v}.jar");
    let (a, b, c) = (jar("1.0"), jar("1.1"), jar("1.2"));
    let (a, b, c) = tokio::join!(get(&s.client, &a, &[]), get(&s.client, &b, &[]), get(&s.client, &c, &[]));
    assert_eq!([a, b, c].iter().filter(|r| r.0 == StatusCode::OK && r.2.is_some()).count(), 1);
    assert_eq!(s.store.signers("maven", "org.x:lib").unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn googles_second_address_cannot_be_disguised() {
    let s = setup().await;
    s.registry.put("dl.google.com/android/maven%32/androidx/x/y/1.0/y-1.0.jar", &[], "unchecked");
    assert_eq!(get(&s.client, "dl.google.com/android/maven%32/androidx/x/y/1.0/y-1.0.jar", &[]).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_slips_past_the_check() {
    let s = setup().await;
    publish(&s.registry);
    s.store.set("signed:maven", 1).unwrap();
    let good = signed("data.bin");
    // Another status for the same thing.
    maven(&s.registry, "1.0", Some("ed25519"), &good);
    s.registry.put(&format!("{CENTRAL}/1.0/lib-1.0.jar"), &[("status", "203".into())], "something else");
    assert!(get(&s.client, &format!("{CENTRAL}/1.0/lib-1.0.jar"), &[]).await.0.is_server_error());
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    let tarball = format!("{NPM}/a/-/a-1.0.0.tgz");
    s.registry.put(&tarball, &[("status", "203".into())], "something else");
    assert!(get(&s.client, &tarball, &[]).await.0.is_server_error());
    // A redirect to a changed file. Without a login the fake never redirects.
    s.registry.moved.lock().unwrap().insert(tarball.clone(), format!("https://{STORAGE}/a.tgz"));
    s.registry.put(&format!("{STORAGE}/a.tgz"), &[], "something else");
    assert_eq!(get(&s.client, &tarball, &[("authorization", "x")]).await.2, None);
    s.registry.put(&tarball, &[], "something else");
    assert_eq!(get(&s.client, &tarball, &[("range", "bytes=0-")]).await.2, None);
    // The whole file, although only a part was asked for.
    s.registry.put(&tarball, &[], "something else");
    assert_eq!(get(&s.client, &tarball, &[("range", "bytes=1-")]).await.2, None);
    // An address that looks like the one of a signature.
    maven(&s.registry, "1.1", None, &good);
    for end in ["?.asc", "?x=.sha1"] {
        assert_eq!(get(&s.client, &format!("{CENTRAL}/1.1/lib-1.1.jar{end}"), &[]).await.0, StatusCode::FORBIDDEN, "{end}");
    }
    // A question whether it changed gets the file.
    maven(&s.registry, "1.2", Some("ed25519"), &good);
    s.registry.put(&format!("{CENTRAL}/1.2/lib-1.2.jar"), &[("etag", "x".into())], good.clone());
    assert_eq!(get(&s.client, &format!("{CENTRAL}/1.2/lib-1.2.jar"), &[("if-none-match", "x")]).await.2.as_deref(), Some(&good[..]));
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_knows_without_the_key_servers() {
    let s = setup().await;
    maven(&s.registry, "1.0", Some("ed25519"), &signed("data.bin"));
    s.store.set("signed:maven", 1).unwrap();
    let url = format!("{CENTRAL}/1.0/lib-1.0.jar");
    // Both answer that they do not have it.
    assert_eq!(get(&s.client, &url, &[]).await.0, StatusCode::FORBIDDEN);
    // An unsigned one is not the same as one that cannot be checked right now.
    let s = setup().await;
    maven(&s.registry, "1.0", Some("ed25519"), &signed("data.bin"));
    s.store.set("signed:maven", 1).unwrap();
    s.registry.broken.lock().unwrap().extend(KEYS.map(str::to_owned));
    assert!(get(&s.client, &url, &[]).await.0.is_server_error());
    assert!(s.store.waiting(now()).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bottle_is_known_by_its_manifest() {
    const BREW: &str = "ghcr.io/v2/homebrew/core/jq";
    let s = setup().await;
    let (content, other) = ("a bottle", "another bottle");
    let digest = |text: &str| sha(&aws_lc_rs::digest::SHA256, text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (known, unknown) = (format!("{BREW}/blobs/sha256:{}", digest(content)), format!("{BREW}/blobs/sha256:{}", digest(other)));
    let manifest = format!(
        r#"{{"manifests":[{{"annotations":{{"sh.brew.bottle.digest":"{}"}}}}],"annotations":{{"org.opencontainers.image.created":"{}","org.opencontainers.image.version":"1.8.2"}}}}"#,
        digest(content),
        iso(now() - DAY)
    );
    s.registry.put(&format!("{BREW}/manifests/1.8.2"), &[], manifest.clone());
    s.registry.put(&known, &[], content);
    s.registry.put(&unknown, &[], other);
    let (status, _, body) = get(&s.client, &format!("{BREW}/manifests/1.8.2"), &[]).await;
    assert_eq!((status, body.unwrap()), (StatusCode::OK, manifest.into()), "unchanged");
    let versions = || {
        s.store.flush();
        s.store
            .query("SELECT version, result FROM event ORDER BY id", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
    };
    assert_eq!(get(&s.client, &known, &[]).await.0, StatusCode::OK, "new versions do not wait, since there is no way to get an older one");
    assert_eq!(get(&s.client, &unknown, &[]).await.0, StatusCode::OK);
    assert_eq!(versions(), [("1.8.2".into(), "ok".into()), (digest(other)[..12].into(), "ok".into())]);
    s.store.set("wait:homebrew", 1).unwrap();
    let (status, _, body) = get(&s.client, &known, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&body.unwrap()).contains("1.8.2"));
    s.store
        .approve(&Approval {
            eco: Some("homebrew".into()),
            package: Some("jq".into()),
            version: Some("1.8.2".into()),
            expires: None,
            published: None,
        })
        .unwrap();
    assert_eq!(get(&s.client, &known, &[]).await.0, StatusCode::OK);
    s.registry.put(&known, &[], "changed!");
    let (_, _, body) = get(&s.client, &known, &[]).await;
    assert!(body.is_none(), "a changed file never arrives complete");
}

/// Whether a client that trusts `authority` accepts its certificate for a server.
async fn accepts(authority: &Authority, name: &str) -> bool {
    let (a, b) = tokio::io::duplex(1 << 16);
    let acceptor = tokio_rustls::TlsAcceptor::from(authority.server.clone());
    tokio::spawn(async move { acceptor.accept(b).await.map(drop) });
    let config =
        rustls::ClientConfig::builder_with_provider(provider::default_provider().into()).with_safe_default_protocol_versions().unwrap();
    let config = config.with_root_certificates(trust(&authority.root_pem)).with_no_client_auth();
    tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name.to_owned().try_into().unwrap(), a).await.is_ok()
}

#[tokio::test]
async fn a_certificate_can_stand_for_one_address() {
    for (hosts, good, bad) in [
        (&["10.0.0.12"][..], &["10.0.0.12"][..], &["10.0.0.13", "fd00::12", "a.test"][..]),
        (&["fd00::12"], &["fd00::12"], &["fd00::13", "10.0.0.12", "a.test"]),
        (&["10.0.0.12", "a.test", "fd00::12"], &["10.0.0.12", "a.test", "fd00::12"], &["10.0.0.13", "b.test", "fd00::13"]),
        (&["a.test"], &["a.test"], &["10.0.0.12", "fd00::12"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let authority = Authority::open(dir.path(), "Own", hosts).unwrap();
        for name in good {
            assert!(accepts(&authority, name).await, "{name} of {hosts:?}");
        }
        for name in bad {
            assert!(!accepts(&authority, name).await, "{name} of {hosts:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_this_mac_does_not_trust_is_noticed() {
    let s = setup().await;
    let stranger = Upstream::fixed(RootCertStore::empty(), everywhere(s.address)).unwrap();
    let authority = Authority::open(s.dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    let server = |upstream| server::Server::new(Engine::new(s.store.clone(), upstream), &authority);
    assert!(server(stranger).distrusts(MIRROR).await);
    assert!(!server(s.upstream.clone()).distrusts(MIRROR).await, "an answer of any kind will do");
    assert!(
        !server(Upstream::fixed(RootCertStore::empty(), [(MIRROR.to_owned(), "127.0.0.1:1".parse().unwrap())].into()).unwrap())
            .distrusts(MIRROR)
            .await,
        "only not there"
    );
}

/// macOS trusts our certificates, so a copy of their keys would do to stand in for a registry towards us.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_with_one_of_our_own_keys_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let authority = Authority::open(dir.path(), "Guardian Shield", &server::hosts()).unwrap();
    // Whoever has our keys and is in the network.
    let registry = Registry::default();
    registry.put(&format!("{NPM}/a"), &[], "theirs");
    let address = listen(authority.server.clone(), registry.clone()).await;
    let upstream = || Upstream::fixed(trust(&authority.root_pem), everywhere(address)).unwrap();
    let ask = |client: Upstream| async move { get(&client, &format!("{NPM}/a"), &[]).await.0 };
    assert_eq!(ask(upstream()).await, StatusCode::OK, "the certificate itself is in order");
    registry.asked();

    let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
    let ours = upstream();
    server::Server::new(Engine::new(store.clone(), ours.clone()), &authority);
    let refused = ours.send(Request::get(format!("https://{NPM}/a")).body(Body::Empty).unwrap()).await.unwrap_err();
    assert!(format!("{refused:?}").contains("made on this Mac"), "{refused:?}");

    // After a restart with other certificates, the old ones are still known.
    let later = upstream();
    let other = Authority::open(&dir.path().join("new"), "Guardian Shield", &server::hosts()).unwrap();
    server::Server::new(Engine::new(store, later.clone()), &other);
    assert_eq!(ask(later).await, StatusCode::BAD_GATEWAY);
    assert_eq!(registry.asked(), [""; 0], "nothing was sent to it");
}

#[cfg(target_os = "macos")]
#[test]
fn the_keys_stay_out_of_backups() {
    let dir = tempfile::tempdir().unwrap();
    let marked = |file: &str| {
        let out = std::process::Command::new("/usr/bin/xattr").arg(dir.path().join(file)).output().unwrap();
        String::from_utf8(out.stdout).unwrap().contains("com_apple_backup_excludeItem")
    };
    Authority::open(dir.path(), "Own", &["a.test"]).unwrap();
    assert!(marked("leaves.pem"));
    assert!(!marked("root.pem"), "only the keys");
    // Keys from before are marked when they are loaded.
    let status = std::process::Command::new("/usr/bin/xattr").arg("-c").arg(dir.path().join("leaves.pem")).status().unwrap();
    assert!(status.success() && !marked("leaves.pem"));
    Authority::open(dir.path(), "Own", &["a.test"]).unwrap();
    assert!(marked("leaves.pem"));
}

/// The server for tools on this Mac, before the same fake registry.
async fn local_server(s: &Setup, tls: bool) -> (String, Upstream) {
    let authority = tls.then(|| local::certificate(&s.dir.path().join("local")).unwrap());
    let server = local::Local::new(s.engine.clone(), authority.as_ref());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(server.serve(listener, |_, _| Arc::new(Unknown)));
    let roots = authority.as_ref().map_or_else(RootCertStore::empty, |a| trust(&a.root_pem));
    (address.to_string(), Upstream::fixed(roots, HashMap::new()).unwrap())
}

/// Sends one request as it is written, and returns the whole answer.
async fn raw(address: &str, request: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream.write_all(request.replace("HERE", address).as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

fn status(answer: &str) -> u16 {
    answer.split(' ').nth(1).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_asks_our_server_gets_checked_packages() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.1.0", DAY)], &[]);
    let (address, client) = local_server(&s, true).await;
    let get = |path: &'static str| {
        let request = Request::get(format!("https://{address}{path}")).header("host", &address).body(Body::Empty).unwrap();
        let client = client.clone();
        async move {
            let response = client.send(request).await.unwrap();
            (response.status(), response.into_body().collect().await.unwrap().to_bytes())
        }
    };
    let (found, listing) = get("/a").await;
    assert_eq!(found, StatusCode::OK);
    let listing: serde_json::Value = serde_json::from_slice(&listing).unwrap();
    assert_eq!(listing["versions"].as_object().unwrap().len(), 1, "the new version waits");
    assert_eq!(get("/a/-/a-1.0.0.tgz").await, (StatusCode::OK, Bytes::from("a@1.0.0")));
    assert_eq!(get("/a/-/a-1.1.0.tgz").await.0, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn links_lead_back_to_our_server() {
    let s = setup().await;
    let file = "my_pkg-1.0-py3-none-any.whl";
    let doc = serde_json::json!({"name": "my-pkg", "files": [{"filename": file,
        "url": format!("https://files.pythonhosted.org/packages/{file}"), "upload-time": iso(now() - 30 * DAY),
        "hashes": {"sha256": sha(&aws_lc_rs::digest::SHA256, b"wheel").iter().map(|b| format!("{b:02x}")).collect::<String>()}}]});
    s.registry.put("pypi.org/simple/my-pkg/", &[], doc.to_string());
    s.registry.put(&format!("files.pythonhosted.org/packages/{file}"), &[], "wheel");
    let (address, _) = local_server(&s, false).await;
    let get = |path: &str, more: &str| {
        let request = format!("GET {path} HTTP/1.1\r\nHost: HERE\r\n{more}Connection: close\r\n\r\n");
        let address = address.clone();
        async move { raw(&address, &request).await }
    };
    let moved = format!("http://{address}/_pypi-files/packages/{file}");
    for accept in ["application/vnd.pypi.simple.v1+json", "text/html"] {
        let listing = get("/_pypi/simple/my-pkg/", &format!("Accept: {accept}\r\n")).await;
        assert!(listing.contains(&moved) && !listing.contains("files.pythonhosted.org"), "{listing}");
    }
    assert!(get(&format!("/_pypi-files/packages/{file}"), "").await.ends_with("wheel"));
    let config = get("/_cargo/config.json", "").await;
    assert!(config.contains(&format!(r#""dl":"http://{address}/_crates/crates""#)), "{config}");
    // The listing that other tools get is unchanged.
    let kept = self::get(&s.client, "pypi.org/simple/my-pkg/", &[("accept", "application/vnd.pypi.simple.v1+json")]).await.2.unwrap();
    assert!(String::from_utf8_lossy(&kept).contains("https://files.pythonhosted.org/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn maven_and_gradle_get_checked_libraries_from_our_server() {
    let s = setup().await;
    let (address, _) = local_server(&s, false).await;
    let get = |path: &str| {
        let request = format!("GET {path} HTTP/1.1\r\nHost: HERE\r\nConnection: close\r\n\r\n");
        let address = address.clone();
        async move { raw(&address, &request).await }
    };
    let list = |v: &str| {
        format!("<metadata><versioning><latest>2.0</latest><release>2.0</release><versions>{v}</versions></versioning></metadata>")
    };
    // Central, Google's repository under both of its addresses, and the plugin portal: the same checks as without the server.
    for (host, from, mount, own) in [
        ("repo.maven.apache.org", "/maven2", "/_maven/maven2", "org/x/lib"),
        ("repo1.maven.org", "/maven2", "/_repo1/maven2", "org/x/lib"),
        ("dl.google.com", "/dl/android/maven2", "/_google/dl/android/maven2", "androidx/x/lib"),
        ("dl.google.com", "/android/maven2", "/_google/android/maven2", "androidx/x/lib"),
        ("plugins.gradle.org", "/m2", "/_gradle-plugins/m2", "org/x/lib"),
    ] {
        // Google has one repository under two addresses.
        let from = if from == "/android/maven2" { "/dl/android/maven2" } else { from };
        let base = format!("{host}{from}/{own}");
        s.registry.put(&format!("{base}/maven-metadata.xml"), &[], list("<version>1.0</version><version>2.0</version>"));
        for (v, age) in [("1.0", 30 * DAY), ("2.0", DAY)] {
            for kind in ["pom", "jar"] {
                s.registry.put(&format!("{base}/{v}/lib-{v}.{kind}"), &[("last-modified", http_date(now() - age))], format!("{kind} {v}"));
            }
        }
        // The same file twice for the second address of Google, which is rewritten to the first.
        let listing = get(&format!("{mount}/{own}/maven-metadata.xml")).await;
        assert_eq!(status(&listing), 200, "{mount}: {listing}");
        assert!(
            listing.contains("<version>1.0</version>") && !listing.contains("<version>2.0</version>"),
            "{mount}: the new version waits: {listing}"
        );
        assert_eq!(get(&format!("{mount}/{own}/1.0/lib-1.0.jar")).await.split("\r\n\r\n").last(), Some("jar 1.0"), "{mount}");
        assert_eq!(status(&get(&format!("{mount}/{own}/2.0/lib-2.0.jar")).await), 403, "{mount}");
        // A path that leaves the repository does not.
        assert_eq!(status(&get(&format!("{mount}/{own}/../../../../index.html")).await), 404, "{mount}");
    }
    s.registry.put("dl.google.com/chrome/mac/googlechrome.dmg", &[], "chrome");
    s.registry.put("dl.google.com/dl/android/studio/ide-zips/1/android-studio.dmg", &[], "studio");
    s.registry.put("plugins.gradle.org/plugin/org.x", &[], "page");
    s.registry.asked();
    for path in [
        "/_google/chrome/mac/googlechrome.dmg",
        "/_google/dl/android/studio/ide-zips/1/android-studio.dmg",
        "/_google/dl/android/maven2/../../studio/ide-zips/1/android-studio.dmg",
        "/_google/dl/android/maven2/%2e%2e/%2e%2e/chrome/mac/googlechrome.dmg",
        "/_gradle-plugins/plugin/org.x",
        "/_maven/index.html",
    ] {
        assert_eq!(status(&get(path).await), 404, "{path}");
    }
    assert_eq!(s.registry.asked(), [""; 0], "nothing but the repositories goes further");
    // What a registry sets for itself is not passed on.
    s.registry.put(
        "repo.maven.apache.org/maven2/archetype-catalog.xml",
        &[("set-cookie", "__cf_bm=x; Domain=repo.maven.apache.org".into())],
        "<a/>",
    );
    let catalog = get("/_maven/maven2/archetype-catalog.xml").await.to_ascii_lowercase();
    assert!(catalog.ends_with("<a/>") && !catalog.contains("set-cookie"), "{catalog}");
    // A known problem is stopped as it is without the server.
    s.store
        .update_advisories(&[advisory::parse(
            br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"Maven","name":"org.x:lib"},"versions":["1.0"]}]}"#,
        )
        .unwrap()])
        .unwrap();
    let blocked = get("/_maven/maven2/org/x/lib/1.0/lib-1.0.jar").await;
    assert!(status(&blocked) >= 400 && !blocked.ends_with("jar 1.0"), "{blocked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn our_server_answers_only_tools_of_this_mac_that_read() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[]);
    s.registry.put(&format!("{NPM}/-/npm/v1/security/advisories/bulk"), &[], "{}");
    let (address, _) = local_server(&s, false).await;
    let ask = |line: &str, host: &str, more: &str| {
        let request = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{more}Content-Length: 0\r\nConnection: close\r\n\r\n");
        let address = address.clone();
        async move { status(&raw(&address, &request).await) }
    };
    let port = address.rsplit(':').next().unwrap();
    assert_eq!(ask("GET /a", "HERE", "").await, 200);
    for host in [&format!("localhost:{port}"), &format!("evil.test:{port}"), "127.0.0.1", "registry.npmjs.org"] {
        assert_eq!(ask("GET /a", host, "").await, 421, "{host}");
    }
    assert_eq!(ask("GET http://evil.test/a", "HERE", "").await, 421);
    for header in ["Origin: http://evil.test\r\n", "Sec-Fetch-Site: cross-site\r\n"] {
        assert_eq!(ask("GET /a", "HERE", header).await, 403, "{header}");
    }
    s.registry.asked();
    for line in ["PUT /a", "DELETE /a", "POST /a", "POST /_pypi/legacy/", "OPTIONS /a"] {
        assert_eq!(ask(line, "HERE", "").await, 405, "{line}");
    }
    for line in ["GET /_nothing/a", "GET //evil.test/a", "GET /_pypi//evil.test/"] {
        assert_eq!(ask(line, "HERE", "").await, 404, "{line}");
    }
    assert_eq!(s.registry.asked(), [""; 0], "none of this went further");
    assert_eq!(ask("POST /-/npm/v1/security/advisories/bulk", "HERE", "").await, 200, "npm audit only asks");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_is_dropped_without_encryption() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY)], &[("private", String::new())]);
    let (address, _) = local_server(&s, false).await;
    let request = "GET /a HTTP/1.1\r\nHost: HERE\r\nAuthorization: Bearer secret\r\nConnection: close\r\n\r\n";
    assert_eq!(status(&raw(&address, request).await), 404);
    assert!(s.registry.asked().iter().all(|r| !r.contains("+token")));
}

#[tokio::test(flavor = "multi_thread")]
async fn our_server_closes_idle_connections_and_stays_on_this_mac() {
    let s = setup().await;
    let server = local::Local::new(s.engine.clone(), None).patience(std::time::Duration::from_millis(100));
    let open = TcpListener::bind("0.0.0.0:0").await.unwrap();
    assert!(server.clone().serve(open, |_, _| Arc::new(Unknown)).await.is_err());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(server.serve(listener, |_, _| Arc::new(Unknown)));
    let silent = tokio::time::timeout(std::time::Duration::from_secs(5), raw(&address, ""));
    assert!(silent.await.is_ok(), "a silent connection is not kept");
}

#[tokio::test]
async fn the_certificate_of_our_own_server_is_for_this_mac() {
    let dir = tempfile::tempdir().unwrap();
    let authority = local::certificate(dir.path()).unwrap();
    for name in local::ADDRESSES {
        assert!(accepts(&authority, name).await, "{name}");
    }
    for name in [NPM, "127.0.0.2", "localhost"] {
        assert!(!accepts(&authority, name).await, "{name}");
    }
    // Xcode's Python refuses a root that limits addresses.
    let root = CertificateDer::from_pem_slice(authority.root_pem.as_bytes()).unwrap();
    assert!(!root.windows(5).any(|w| w == [6, 3, 0x55, 0x1d, 0x1e]), "no name constraints");
}

#[tokio::test(flavor = "multi_thread")]
async fn our_server_gives_up_on_who_takes_nothing_and_keeps_nobody_for_good() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let s = setup().await;
    let large = 32 << 20;
    s.registry.put(&format!("{NPM}/-/large"), &[], vec![7u8; large]);
    let server = local::Local::new(s.engine.clone(), None).patience(std::time::Duration::from_millis(200));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(server.serve(listener, |_, _| Arc::new(Unknown)));
    let ask = |path: &str| format!("GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n");

    let mut slow = tokio::net::TcpStream::connect(&address).await.unwrap();
    slow.write_all(ask("/-/large").as_bytes()).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let mut got = Vec::new();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), slow.read_to_end(&mut got)).await.expect("closed");
    assert!(got.len() < large, "{} bytes of {large}", got.len());

    // Someone who asks again and again, before the time for silence is over.
    let mut busy = tokio::net::TcpStream::connect(&address).await.unwrap();
    let mut answer = [0; 4096];
    let told = async {
        loop {
            busy.write_all(ask(guardian_proxy::engine::HEALTH).as_bytes()).await.unwrap();
            let n = busy.read(&mut answer).await.unwrap();
            if String::from_utf8_lossy(&answer[..n]).contains("connection: close") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), told).await.expect("told to close");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_user_does_not_get_every_place_of_our_server() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    struct Of(u32);
    impl guardian_proxy::Origin for Of {
        fn resolve(&self) -> (String, String) {
            Default::default()
        }
        fn user(&self) -> Option<u32> {
            Some(self.0)
        }
    }
    let s = setup().await;
    let server = local::Local::new(s.engine.clone(), None).for_one(2);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    // Stands in for the lookup of who connects: the first three are of one user.
    let count = std::sync::atomic::AtomicU32::new(0);
    tokio::spawn(server.serve(listener, move |_, _| Arc::new(Of(u32::from(count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 2)))));
    let ask = format!("GET {} HTTP/1.1\r\nHost: {address}\r\n\r\n", guardian_proxy::engine::HEALTH);
    let mut open = Vec::new();
    let mut answered = Vec::new();
    for _ in 0..4 {
        let mut tool = tokio::net::TcpStream::connect(&address).await.unwrap();
        tool.write_all(ask.as_bytes()).await.unwrap();
        let mut answer = [0; 512];
        answered.push(tool.read(&mut answer).await.is_ok_and(|n| n > 0));
        open.push(tool);
    }
    assert_eq!(answered, [true, true, false, true], "two for the first user, and the other one still gets a place");
    drop(open);
}

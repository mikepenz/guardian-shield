//! The whole path from a client to a registry, with a fake registry that can lie, fail and count.

use bytes::Bytes;
use guardian_core::{DAY, Store, advisory, policy::Approval};
use guardian_proxy::{Authority, Engine, Mirror, Upstream, body::Body, engine::Unknown, now, server};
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
        if self.down.load(Ordering::Relaxed) {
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
                    *out.body_mut() = Full::new(body);
                }
            }
            _ => *out.status_mut() = StatusCode::NOT_FOUND,
        }
        Ok(out)
    }
}

struct Setup {
    registry: Registry,
    store: Arc<Store>,
    client: Upstream,
    dir: tempfile::TempDir,
    upstream: Upstream,
    engine: Arc<Engine>,
}

const MIRROR: &str = "nexus.example";
const STORAGE: &str = "storage.example";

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
    server::hosts().into_iter().chain([MIRROR, STORAGE]).map(|h| (h.to_owned(), address)).collect()
}

fn trust(pem: &str) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
    roots
}

async fn guard(dir: &Path, upstream: Upstream) -> (Arc<Engine>, Upstream) {
    let store = Arc::new(Store::open(&dir.join("t.db")).unwrap());
    let authority = Authority::open(dir, &server::hosts()).unwrap();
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
    let cert = rcgen::CertificateParams::new(server::hosts().iter().chain(&[MIRROR, STORAGE]).map(|h| (*h).to_owned()).collect::<Vec<_>>()).unwrap().self_signed(&key).unwrap();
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
    Setup { registry, store: engine.store.clone(), client, dir, upstream, engine }
}

/// Status and content, or `None` when the transfer was cut off.
async fn get(client: &Upstream, url: &str, headers: &[(&str, &str)]) -> (StatusCode, http::HeaderMap, Option<Bytes>) {
    let mut r = Request::get(format!("https://{url}"));
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let Ok(response) = client.send(r.body(Body::Empty).unwrap()).await else { return (StatusCode::BAD_GATEWAY, http::HeaderMap::new(), None) };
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
    s.store.approve(&Approval { eco: Some("npm".into()), package: Some("a".into()), version: Some("1.1.0".into()), expires: None }).unwrap();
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
    assert_eq!(events(&s.store), [e("1.1.0", "too-new"), e("1.0.0", "ok"), e("1.1.0", "ok"), e("9.0.0", "unknown-date"), ("old".into(), "9.0.0".into(), "unknown-date".into())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn malware_stays_blocked_despite_an_approval() {
    let s = setup().await;
    npm(&s.registry, "a", &[("1.0.0", 30 * DAY), ("1.0.1", 20 * DAY)], &[]);
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.0.1.tgz"), &[]).await.0, StatusCode::OK);
    s.store.update_advisories(&[advisory::parse(br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.1"]}]}"#).unwrap()]).unwrap();
    s.store.approve(&Approval { eco: None, package: None, version: None, expires: None }).unwrap();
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
async fn maven_dates_come_from_the_pom() {
    let s = setup().await;
    let base = "repo.maven.apache.org/maven2/org/x/lib";
    let list = |v: &str| format!("<metadata><versioning><latest>2.0</latest><release>2.0</release><versions>{v}</versions></versioning></metadata>");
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

#[tokio::test(flavor = "multi_thread")]
async fn a_stolen_key_cannot_imitate_other_sites() {
    let dir = tempfile::tempdir().unwrap();
    let authority = Authority::open(dir.path(), &server::hosts()).unwrap();
    let read = |f: &str| std::fs::read_to_string(dir.path().join(f)).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join("issuer.key")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(Authority::open(dir.path(), &server::hosts()).unwrap().root_pem, authority.root_pem, "kept for the next start");
    for (host, accepted) in [(NPM, true), ("bank.example", false), ("npmjs.org", false)] {
        let issuer = rcgen::Issuer::from_ca_cert_pem(&read("issuer.pem"), rcgen::KeyPair::from_pem(&read("issuer.key")).unwrap()).unwrap();
        let key = rcgen::KeyPair::generate().unwrap();
        let leaf = rcgen::CertificateParams::new(vec![host.to_owned()]).unwrap().signed_by(&key, &issuer).unwrap();
        let chain = vec![leaf.der().clone(), CertificateDer::from_pem_slice(read("issuer.pem").as_bytes()).unwrap()];
        let tls = ServerConfig::builder_with_provider(provider::default_provider().into())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, PrivateKeyDer::try_from(key.serialize_der()).unwrap())
            .unwrap();
        let address = listen(tls.into(), Registry::default()).await;
        let client = Upstream::fixed(trust(&authority.root_pem), HashMap::from([(host.to_owned(), address)])).unwrap();
        let result = client.send(Request::get(format!("https://{host}/")).body(Body::Empty).unwrap()).await;
        assert_eq!(result.is_ok(), accepted, "{host}: {:?}", result.err());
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
    assert_eq!(s.store.query("SELECT COUNT(*) FROM listing WHERE key LIKE ?", [format!("https://{MIRROR}/%")], |r| r.get::<_, i64>(0)).unwrap(), [2]);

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
    let (status, headers, body) = get(&s.client, &format!("{NPM}/a/-/a-1.0.0.tgz"), &[("authorization", "Bearer public"), ("cookie", "x")]).await;
    assert_eq!((status, body.unwrap().as_ref()), (StatusCode::OK, &b"a@1.0.0"[..]));
    assert!(!headers.contains_key("location"));
    let asked = s.registry.asked();
    assert!(asked.contains(&format!("GET {MIRROR}/npm/a/-/a-1.0.0.tgz +token")) && asked.contains(&format!("GET {STORAGE}/a/-/a-1.0.0.tgz")), "{asked:?}");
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
    s.registry.put(&format!("repo.maven.apache.org/maven2/{other}/2.0/lib-2.0.pom"), &[("last-modified", http_date(now() - 90 * DAY))], "pom");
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
    let line = |v: &str, age: i64| format!("{}\n", serde_json::json!({"name": "Demo", "vers": v, "cksum": hex(v.as_bytes()), "pubtime": iso(now() - age)}));
    let old = line("1.0.0", 30 * DAY);
    s.registry.put(&format!("{MIRROR}/cargo/de/mo/demo"), &[], old.clone() + &line("1.1.0", DAY));
    s.registry.put(&format!("{MIRROR}/files/de/mo/Demo/1.0.0"), &[], "1.0.0");
    s.registry.put(&format!("{MIRROR}/plain/Demo/1.0.0/download"), &[], "1.0.0");
    s.engine.set_mirror("index.crates.io", Some(Mirror::new(&format!("https://{MIRROR}/cargo"), None).unwrap())).unwrap();
    let config = get(&s.client, "index.crates.io/config.json", &[]).await.2.unwrap();
    assert!(String::from_utf8_lossy(&config).contains("https://static.crates.io/crates"));
    for dl in ["files/{lowerprefix}/{crate}/{version}", "plain"] {
        s.registry.put(&format!("{MIRROR}/cargo/config.json"), &[], serde_json::json!({"dl": format!("https://{MIRROR}/{dl}")}).to_string());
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
    s.registry.put("pypi.org/simple/my-pkg/", &[], serde_json::json!({"name": "my-pkg", "files": [file(old, 30 * DAY), file(new, 20 * DAY)]}).to_string());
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
    let authority = Authority::open(dir.path(), &server::hosts()).unwrap();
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
    let authority = Authority::open(dir.path(), &server::hosts()).unwrap();
    let server = server::Server::new(Engine::new(store, Upstream::fixed(RootCertStore::empty(), HashMap::new()).unwrap()), &authority);
    for accepts in [false, true] {
        let config = rustls::ClientConfig::builder_with_provider(provider::default_provider().into()).with_safe_default_protocol_versions().unwrap();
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
    s.store.update_advisories(&[advisory::parse(br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.0.0"]}]}"#).unwrap()]).unwrap();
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
    s.store.update_advisories(&[advisory::parse(br#"{"id":"MAL-9","affected":[{"package":{"ecosystem":"npm","name":"a"},"versions":["1.2.0"]}]}"#).unwrap()]).unwrap();
    s.store.set("min_age", 0).unwrap();
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.1.0.tgz"), &[]).await.0, StatusCode::OK);
    assert_eq!(get(&s.client, &format!("{NPM}/a/-/a-1.2.0.tgz"), &[]).await.0, StatusCode::FORBIDDEN);
    assert!(s.store.waiting(now()).unwrap().is_empty());
}

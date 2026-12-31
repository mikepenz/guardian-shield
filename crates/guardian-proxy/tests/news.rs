//! A feed is downloaded again only when it changed.

use bytes::Bytes;
use guardian_core::Store;
use guardian_proxy::{Upstream, news::ask};
use guardian_registry::news::{Feed, Item, Kind};
use http::{Response, StatusCode, header};
use http_body_util::Full;
use hyper_util::{
    rt::{TokioExecutor, TokioIo},
    server::conn::auto,
};
use rustls::{
    RootCertStore, ServerConfig,
    crypto::aws_lc_rs as provider,
    pki_types::{CertificateDer, PrivateKeyDer},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::net::TcpListener;

const HOST: &str = "feeds.example";

/// The list is named by its first word. With `probe`, the server is one that cannot say whether it changed.
struct Fake {
    probe: bool,
}

impl Feed for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn name(&self) -> &'static str {
        "Fake"
    }
    fn what(&self) -> &'static str {
        ""
    }
    fn url(&self) -> &'static str {
        "https://feeds.example/list"
    }
    fn latest(&self) -> Option<&'static str> {
        self.probe.then_some("https://feeds.example/latest")
    }
    fn interval(&self) -> i64 {
        3600
    }
    fn parse(&self, body: &[u8]) -> Option<Vec<Item>> {
        let key = String::from_utf8(body.to_vec()).ok()?;
        Some(vec![Item {
            key,
            kind: Kind::Breach,
            day: "2999-01-01".into(),
            severity: 4,
            subject: "A".into(),
            title: "B".into(),
            summary: String::new(),
            cves: vec![],
        }])
    }
    fn page(&self, key: &str) -> String {
        key.to_owned()
    }
}

/// The version that the server has, and the paths that were asked for with what they sent.
#[derive(Clone, Default)]
struct Served {
    version: Arc<Mutex<String>>,
    asked: Arc<Mutex<Vec<String>>>,
}

async fn serve(served: Served) -> Upstream {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec![HOST.to_owned()]).unwrap().self_signed(&key).unwrap();
    let tls = ServerConfig::builder_with_provider(provider::default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    let tls = Arc::new(tls);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let (tls, served) = (tokio_rustls::TlsAcceptor::from(tls.clone()), served.clone());
            tokio::spawn(async move {
                let Ok(tls) = tls.accept(tcp).await else { return };
                let service = hyper::service::service_fn(move |r: http::Request<hyper::body::Incoming>| {
                    let served = served.clone();
                    async move {
                        let version = served.version.lock().unwrap().clone();
                        let had = r.headers().get(header::IF_NONE_MATCH).map(|v| v.to_str().unwrap().to_owned());
                        served.asked.lock().unwrap().push(format!("{} {}", r.uri().path(), had.as_deref().unwrap_or("-")));
                        let unchanged = had.as_deref() == Some(version.as_str());
                        let status = if unchanged { StatusCode::NOT_MODIFIED } else { StatusCode::OK };
                        let body = if unchanged { Bytes::new() } else { Bytes::from(version.clone()) };
                        Ok::<_, std::convert::Infallible>(
                            Response::builder().status(status).header(header::ETAG, version).body(Full::new(body)).unwrap(),
                        )
                    }
                });
                let _ = auto::Builder::new(TokioExecutor::new()).serve_connection(TokioIo::new(tls), service).await;
            });
        }
    });
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(cert.der().to_vec())).unwrap();
    Upstream::fixed(roots, HashMap::from([(HOST.to_owned(), address)])).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_is_downloaded_only_when_it_changed() {
    for probe in [false, true] {
        let served = Served::default();
        *served.version.lock().unwrap() = "one".to_owned();
        let upstream = serve(served.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let feed = Fake { probe };
        let kept = |store: &Store| store.news_since("2000-01-01").unwrap().into_iter().map(|n| n.item.key).collect::<Vec<_>>();
        let asked = || std::mem::take(&mut *served.asked.lock().unwrap());
        // As if the time until the next question had passed.
        let due = |store: &Store| store.news_asked(&feed, 0).unwrap();

        let store = Store::open(&path).unwrap();
        ask(&store, &upstream, &feed).await.unwrap();
        assert!(asked().is_empty(), "a feed that is off is not asked");
        store.set("feed:fake", 1).unwrap();
        ask(&store, &upstream, &feed).await.unwrap();
        assert_eq!(kept(&store), ["one"]);
        assert_eq!(asked(), if probe { vec!["/latest -", "/list -"] } else { vec!["/list -"] });

        // Also after a restart, nothing is asked before its time.
        drop(store);
        let store = Store::open(&path).unwrap();
        ask(&store, &upstream, &feed).await.unwrap();
        assert!(asked().is_empty());

        // Unchanged, the list is not sent again.
        due(&store);
        ask(&store, &upstream, &feed).await.unwrap();
        assert_eq!(asked(), if probe { vec!["/latest -"] } else { vec!["/list one"] });
        assert_eq!(kept(&store), ["one"]);

        *served.version.lock().unwrap() = "two".to_owned();
        due(&store);
        ask(&store, &upstream, &feed).await.unwrap();
        assert_eq!(kept(&store), ["two"]);
        assert_eq!(asked(), if probe { vec!["/latest -", "/list -"] } else { vec!["/list one"] });

        // Turned off and on again, it starts over, however short ago it was.
        store.clear_news(&feed).unwrap();
        ask(&store, &upstream, &feed).await.unwrap();
        assert_eq!(kept(&store), ["two"]);
    }
}

//! A list of warnings is downloaded only when it changed, and one that cannot be read takes nothing away.

use bytes::Bytes;
use guardian_core::Store;
use guardian_proxy::{
    Upstream,
    sync::{Kind, Sync, Update},
};
use guardian_registry::by_id;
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

const HOST: &str = "raw.githubusercontent.com";

/// What the server has, which is its version too, and what it was sent as the known version.
#[derive(Clone, Default)]
struct Served {
    body: Arc<Mutex<(String, Bytes)>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Served {
    fn put(&self, version: &str, body: impl Into<Bytes>) {
        *self.body.lock().unwrap() = (version.to_owned(), body.into());
    }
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
                        let (version, body) = served.body.lock().unwrap().clone();
                        let had = r.headers().get(header::IF_NONE_MATCH).map(|v| v.to_str().unwrap().to_owned());
                        served.asked.lock().unwrap().push(had.clone().unwrap_or_else(|| "-".to_owned()));
                        let unchanged = had.as_deref() == Some(version.as_str());
                        let status = if unchanged { StatusCode::NOT_MODIFIED } else { StatusCode::OK };
                        let body = if unchanged { Bytes::new() } else { body };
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
async fn a_list_is_loaded_when_it_changed_and_a_bad_one_takes_nothing_away() {
    let served = Served::default();
    let upstream = serve(served.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
    let eco = by_id("vscode").unwrap();
    let list = &eco.warning_lists()[0];
    let into = store.clone();
    let import = Box::new(move |kind, eco: &dyn guardian_registry::Ecosystem, path: &std::path::Path| {
        assert_eq!(kind, Kind::Warnings("removed"));
        into.import_warnings(eco, &eco.warning_lists()[0], path)?;
        Ok(())
    });
    let sync = Sync { store: store.clone(), upstream, import };
    let table = |name: &str| format!("| Extension Identifier | Removal Date | Type |\n|---|---|---|\n| {name} | 1/2/2025 | Malware |\n");
    // As if a day had passed.
    let due = || store.set_state("list_seen:vscode:removed", "0").unwrap();
    let ask = || sync.warnings(eco, list);
    let asked = || std::mem::take(&mut *served.asked.lock().unwrap());
    let known = || {
        let all = store.find_alerts(1).unwrap();
        all.into_iter().map(|a| a.package).collect::<Vec<_>>()
    };

    // Nothing is fetched for a Mac without extensions.
    served.put("1", table("pub.one"));
    assert_eq!(ask().await.unwrap(), Update::Unchanged);
    assert!(asked().is_empty());

    let installed = [("pub.one", "1.0.0"), ("pub.two", "1.0.0"), ("pub.three", "1.0.0")].map(|(p, v)| (p.to_owned(), v.to_owned()));
    store.import("vscode", "Visual Studio Code", 1, &installed).unwrap();
    assert_eq!(ask().await.unwrap(), Update::Complete);
    assert_eq!((asked(), known()), (vec!["-".to_owned()], vec!["pub.one".to_owned()]));

    // Asked once a day, and answered without the list if that is still the same.
    assert_eq!(ask().await.unwrap(), Update::Unchanged);
    assert!(asked().is_empty());
    due();
    assert_eq!(ask().await.unwrap(), Update::Unchanged);
    assert_eq!(asked(), ["1"]);

    served.put("2", table("pub.two"));
    due();
    assert_eq!(ask().await.unwrap(), Update::Complete);
    assert_eq!((asked(), known()), (vec!["1".to_owned()], vec!["pub.two".to_owned()]));

    // An empty list, another file and one that is too large leave what was known, and are asked for again.
    let large = table("pub.three") + &" ".repeat(list.largest);
    for (version, body) in [("3", String::new()), ("4", "<html></html>".to_owned()), ("5", large)] {
        served.put(version, body);
        due();
        assert!(ask().await.is_err(), "{version}");
        assert_eq!(asked(), ["2"], "{version}: the version that is known stays");
        assert!(known().is_empty());
        store.import("vscode", "Visual Studio Code", 2, &installed).unwrap();
        assert_eq!(store.findings(None).unwrap().iter().map(|f| f.package.as_str()).collect::<Vec<_>>(), ["pub.two"], "{version}");
    }
}

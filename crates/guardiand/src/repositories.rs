//! Repositories that the tools of a person use besides the public ones: what was found, and what is done about each.
//!
//! Checked ones have a certificate authority of their own. So nothing that goes wrong while a person adds one can touch
//! the public registries, and that authority can vouch for nothing but the servers they chose.

use guardian_core::{
    Store,
    store::{Decision, Repository},
};
use guardian_proxy::{Authority, Error, ca::ROOT, server, server::Server, site::Own};
use guardian_registry::{Address, Request, by_id, classify, for_host};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, RwLock},
};
use tokio::sync::watch;

const NAME: &str = "Guardian Shield added repositories";

/// What the app found in settings and lockfiles.
#[derive(Deserialize, Debug)]
pub struct Found {
    ecosystem: String,
    address: String,
    places: Vec<String>,
}

pub struct Repositories {
    store: Arc<Store>,
    server: Server,
    /// The folder of the service.
    dir: PathBuf,
    /// The certificate for the public registries.
    main: String,
    known: RwLock<Arc<Vec<Repository>>>,
    /// Which connections the extension should hand over, as a line for it.
    places: watch::Sender<String>,
    /// Where packages could be asked for without encryption. Containers have no extension that knows the servers.
    plain: watch::Sender<BTreeSet<u16>>,
    /// Two changes at once would mix up the certificates.
    changing: Mutex<()>,
}

/// Whether a certificate can stand for a server, and for nothing else than that.
fn can_be_checked(a: &Address) -> bool {
    let one = match a.ip() {
        Some(IpAddr::V4(ip)) => !(ip.is_multicast() || ip.is_broadcast()),
        // Those that count only on one cable or Wi-Fi mean another machine on the next.
        Some(IpAddr::V6(ip)) => !(ip.is_multicast() || ip.is_unicast_link_local()),
        None => a.host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
    };
    a.secure && one && !a.is_local() && for_host(&a.host).is_none()
}

fn hosts(all: &[Repository]) -> BTreeSet<&str> {
    all.iter().map(|r| r.address.host.as_str()).collect()
}

impl Repositories {
    pub fn open(store: Arc<Store>, server: Server, dir: &Path, main: &str) -> Result<Self, Error> {
        let this = Self {
            store,
            server,
            dir: dir.to_owned(),
            main: main.to_owned(),
            known: RwLock::default(),
            places: watch::channel(String::new()).0,
            plain: watch::channel(BTreeSet::new()).0,
            changing: Mutex::default(),
        };
        this.refresh()?;
        // Whatever is wrong with an added repository, the public registries have to be checked.
        if let Err(e) = this.serve() {
            guardian_log::error!("added repositories are not available: {e}");
        }
        Ok(this)
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn known(&self) -> Arc<Vec<Repository>> {
        self.known.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn places(&self) -> watch::Receiver<String> {
        self.places.subscribe()
    }
    pub fn plain(&self) -> watch::Receiver<BTreeSet<u16>> {
        self.plain.subscribe()
    }

    /// Reads the decisions again, and tells the extension if they change what it has to hand over.
    pub fn refresh(&self) -> Result<(), Error> {
        let known = self.store.repositories()?;
        let strict = self.store.policy().require_https;
        let mut places: BTreeSet<(&str, u16)> =
            server::hosts().into_iter().flat_map(|h| [(h, 443), (h, 80)]).filter(|(_, port)| strict || *port == 443).collect();
        places.extend(
            known
                .iter()
                .filter(|r| r.decision == Decision::Covered || (strict && self.refused(r)))
                .map(|r| (r.address.host.as_str(), r.address.port)),
        );
        let plain = known.iter().filter(|r| self.refused(r)).map(|r| r.address.port).chain([80]).filter(|_| strict).collect();
        self.plain.send_if_modified(|old| {
            *old != plain && {
                *old = plain;
                true
            }
        });
        let line = json!({ "places": places }).to_string();
        self.places.send_if_modified(|old| {
            *old != line && {
                old.clone_from(&line);
                true
            }
        });
        *self.known.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(known);
        Ok(())
    }

    fn refused(&self, r: &Repository) -> bool {
        !r.address.secure && r.decision != Decision::Allowed
    }

    /// Puts the checked ones into use, with the certificate that is there for them.
    fn serve(&self) -> Result<(), Error> {
        let known = self.known();
        let covered: Vec<Repository> = known.iter().filter(|r| r.decision == Decision::Covered).cloned().collect();
        let authority = if covered.is_empty() {
            None
        } else {
            Some(Authority::open(&self.folder(), NAME, &hosts(&covered).into_iter().collect::<Vec<_>>())?)
        };
        crate::write_trust(
            &self.dir,
            &[Some(self.main.as_str()), authority.as_ref().map(|a| a.root_pem.as_str())].into_iter().flatten().collect::<Vec<_>>(),
            crate::local::root(&self.dir, &self.store).as_deref(),
        )?;
        self.server.add(
            covered.into_iter().map(|r| Own { ecosystem: r.ecosystem, address: r.address, waits: r.waits }).collect(),
            authority.as_ref(),
        );
        Ok(())
    }

    fn folder(&self) -> PathBuf {
        self.dir.join(guardian_setup::ADDED)
    }
    fn next(&self) -> PathBuf {
        self.dir.join(format!("{}.next", guardian_setup::ADDED))
    }

    pub fn all(&self) -> Result<Value, Error> {
        let strict = self.store.policy().require_https;
        let row = |r: &Repository| {
            let status = match r.decision {
                Decision::Covered => "checked",
                _ if r.address.secure => "open",
                _ if strict && self.refused(r) => "refused",
                _ => "unsafe",
            };
            json!({ "id": r.id, "ecosystem": r.ecosystem, "name": by_id(&r.ecosystem).map(|e| e.name()), "address": r.address.shown(), "host": r.address.host,
                "status": status, "can_be_checked": can_be_checked(&r.address), "allowed": r.decision == Decision::Allowed, "waits": r.waits, "places": r.places })
        };
        Ok(self.known().iter().map(row).collect())
    }

    pub fn found(&self, found: Vec<Found>) -> Result<(), Error> {
        let all: Vec<_> = found
            .into_iter()
            .filter(|f| by_id(&f.ecosystem).is_some())
            .filter_map(|f| Some((f.ecosystem, Address::parse(&f.address).filter(|a| !a.is_local())?, f.places)))
            .collect();
        if self.store.found_repositories(&all)? { self.refresh() } else { Ok(()) }
    }

    fn chosen(&self, ids: &[i64]) -> Result<Vec<Repository>, Error> {
        let known = self.known();
        let pick = |id: &i64| known.iter().find(|r| r.id == *id).filter(|r| can_be_checked(&r.address)).cloned();
        Ok(ids.iter().map(pick).collect::<Option<_>>().ok_or("this repository cannot be checked")?)
    }

    /// Makes the certificate for exactly these repositories. The person has to trust it before they are checked.
    /// Nothing changes yet. `certificate` is empty if the present one is enough.
    pub fn prepare(&self, ids: &[i64]) -> Result<Value, Error> {
        let _turn = self.turn();
        let chosen = self.chosen(ids)?;
        let known = self.known();
        let now: Vec<Repository> = known.iter().filter(|r| r.decision == Decision::Covered).cloned().collect();
        if chosen.is_empty() || hosts(&chosen) == hosts(&now) {
            return Ok(json!({ "certificate": null }));
        }
        // Our service would refuse such a server, and every tool would fail from then on.
        let new: BTreeSet<String> = chosen.iter().filter(|r| r.decision != Decision::Covered).map(|r| r.address.authority()).collect();
        let distrusted = tokio::runtime::Handle::current().block_on(async {
            let mut asked = tokio::task::JoinSet::new();
            for host in new {
                let server = self.server.clone();
                asked.spawn(async move { server.distrusts(&host).await.then_some(host) });
            }
            asked.join_all().await.into_iter().flatten().min()
        });
        if let Some(host) = distrusted {
            return Err(format!("distrusted {host}").into());
        }
        let next = Authority::open(&self.next(), NAME, &hosts(&chosen).into_iter().collect::<Vec<_>>())?;
        self.server.refuse(&next);
        Ok(json!({ "certificate": self.next().join(ROOT) }))
    }

    /// Checks exactly these from now on, with the certificate that was made for them.
    pub fn cover(&self, ids: &[i64]) -> Result<(), Error> {
        let _turn = self.turn();
        let chosen = self.chosen(ids)?;
        let known = self.known();
        let now: Vec<Repository> = known.iter().filter(|r| r.decision == Decision::Covered).cloned().collect();
        if !chosen.is_empty() && hosts(&chosen) != hosts(&now) {
            // Made anew, it would be one that nobody trusts.
            let made = Authority::is_for(&self.next(), NAME, &hosts(&chosen).into_iter().collect::<Vec<_>>());
            if !made {
                return Err("the certificate for these repositories is missing".into());
            }
            let _ = fs::remove_dir_all(self.folder());
            fs::rename(self.next(), self.folder())?;
        }
        for r in now.iter().filter(|r| !ids.contains(&r.id)) {
            self.store.decide_repository(r.id, Decision::None)?;
        }
        for r in chosen.iter().filter(|r| r.decision != Decision::Covered) {
            self.store.decide_repository(r.id, Decision::Covered)?;
        }
        self.refresh()?;
        self.serve()?;
        if ids.is_empty() {
            let _ = fs::remove_dir_all(self.folder());
        }
        Ok(())
    }

    /// Lets one repository be used without encryption, or no longer.
    pub fn allow(&self, id: i64, on: bool) -> Result<(), Error> {
        if self.known().iter().find(|r| r.id == id).is_none_or(|r| r.address.secure) {
            return Err("this repository is encrypted already".into());
        }
        self.store.decide_repository(id, if on { Decision::Allowed } else { Decision::None })?;
        self.refresh()
    }

    pub fn waits(&self, id: i64, on: bool) -> Result<(), Error> {
        let _turn = self.turn();
        self.store.repository_waits(id, on)?;
        self.refresh()?;
        self.serve()
    }

    /// What a request without encryption asks for, if it is for a package: ecosystem, package and version, as far as they
    /// are known. Other pages of the same server are nobody's business.
    pub fn asks(&self, host: &str, port: u16, path: &str) -> Option<(&'static str, String, String)> {
        if port == 80
            && let Some((eco, host)) = for_host(host)
        {
            let usual = eco.usual_path(host, path);
            return match classify(eco, host, usual.as_deref().unwrap_or(path)) {
                Request::Listing { package, .. } => Some((eco.id(), package, String::new())),
                Request::Artifact { package, version, .. } => Some((eco.id(), package, version)),
                _ => None,
            };
        }
        let known = self.known();
        let below = |base: &str| path.starts_with(base) || path.split('?').next() == Some(base.trim_end_matches('/'));
        let r = known
            .iter()
            .find(|r| self.refused(r) && r.address.port == port && r.address.host.eq_ignore_ascii_case(host) && below(&r.address.path))?;
        let eco = by_id(&r.ecosystem)?;
        Some(match guardian_registry::classify_below(eco, &r.address.path, path) {
            Request::Artifact { package, version, .. } => (eco.id(), package, version),
            Request::Listing { package, .. } => (eco.id(), package, String::new()),
            _ => (eco.id(), String::new(), String::new()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_proxy::{Engine, Upstream};

    fn open(dir: &Path) -> Repositories {
        let store = Arc::new(Store::open(&dir.join("a.db")).unwrap());
        let authority = Authority::open(dir, "Guardian Shield", &server::hosts()).unwrap();
        let server = Server::new(Engine::new(store.clone(), Upstream::new().unwrap()), &authority);
        Repositories::open(store, server, dir, &authority.root_pem).unwrap()
    }
    fn found(ecosystem: &str, address: &str) -> Found {
        Found { ecosystem: ecosystem.into(), address: address.into(), places: vec!["/p".into()] }
    }
    fn id(r: &Repositories, host: &str) -> i64 {
        r.known().iter().find(|r| r.address.host == host).unwrap().id
    }
    fn certificates(dir: &Path) -> usize {
        fs::read_to_string(dir.join(guardian_setup::CERTIFICATE)).unwrap().matches("BEGIN CERTIFICATE").count()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_repository_is_checked_only_with_the_certificate_that_was_shown() {
        let dir = tempfile::tempdir().unwrap();
        let r = open(dir.path());
        r.found(vec![
            found("npm", "https://npm.corp.test/r/"),
            found("maven", "https://jitpack.example"),
            found("npm", "https://10.0.0.1/r"),
            found("npm", "https://localhost/r"),
            found("gone", "https://x.test"),
        ])
        .unwrap();
        assert_eq!(r.known().len(), 3);
        let (a, b, ip) = (id(&r, "npm.corp.test"), id(&r, "jitpack.example"), id(&r, "10.0.0.1"));
        assert!(tokio::task::block_in_place(|| r.prepare(&[99])).is_err(), "not known");
        let address = |t: &str| Address::parse(t).unwrap();
        assert!(
            can_be_checked(&r.known().iter().find(|k| k.id == ip).unwrap().address) && can_be_checked(&address("https://[fd00::1]:8443/r"))
        );
        for not in ["http://10.0.0.1/", "https://[fe80::1]/", "https://224.0.0.1/", "https://127.0.0.1/", "https://registry.npmjs.org/"] {
            assert!(!can_be_checked(&address(not)), "{not}");
        }
        assert!(r.cover(&[a]).is_err(), "nobody could trust it yet");
        assert_eq!(certificates(dir.path()), 1);

        let shown = fs::read_to_string(tokio::task::block_in_place(|| r.prepare(&[a])).unwrap()["certificate"].as_str().unwrap()).unwrap();
        assert!(r.cover(&[a, b]).is_err(), "made for one, not for two");
        assert!(!r.server.checks("npm.corp.test"));
        r.cover(&[a]).unwrap();
        assert!(r.server.checks("npm.corp.test") && !r.server.checks("jitpack.example"));
        assert!(fs::read_to_string(dir.path().join(guardian_setup::CERTIFICATE)).unwrap().contains(shown.trim()));
        assert_eq!(certificates(dir.path()), 2);
        assert!(r.places().borrow().contains("[\"npm.corp.test\",443]"));
        assert_eq!(tokio::task::block_in_place(|| r.prepare(&[a])).unwrap()["certificate"], Value::Null, "nothing new to trust");
        r.waits(a, false).unwrap();

        // The next start uses the same one.
        drop(r);
        let r = open(dir.path());
        assert!(r.server.checks("npm.corp.test") && !r.known().iter().find(|k| k.id == a).unwrap().waits);
        assert!(fs::read_to_string(dir.path().join(guardian_setup::CERTIFICATE)).unwrap().contains(shown.trim()));
        r.cover(&[]).unwrap();
        assert!(!r.server.checks("npm.corp.test"));
        assert_eq!(certificates(dir.path()), 1);
    }

    #[tokio::test]
    async fn only_packages_without_encryption_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let r = open(dir.path());
        r.found(vec![found("maven", "http://nexus.corp.test:8081/repository/maven")]).unwrap();
        let jar = "/repository/maven/com/x/lib/1.0/lib-1.0.jar";
        assert_eq!(r.asks("Nexus.corp.test", 8081, jar), Some(("maven", "com.x:lib".into(), "1.0".into())));
        assert_eq!(r.asks("nexus.corp.test", 8081, "/repository/maven"), Some(("maven", String::new(), String::new())));
        for (host, port, path) in [
            ("nexus.corp.test", 80, jar),
            ("nexus.corp.test", 8081, "/repository/maven-other/x"),
            ("nexus.corp.test", 8081, "/"),
            ("example.com", 80, "/"),
            ("pypi.org", 80, "/"),
            ("dl.google.com", 80, "/chrome/x.dmg"),
        ] {
            assert_eq!(r.asks(host, port, path), None, "{host}:{port}{path}");
        }
        assert_eq!(r.asks("repo1.maven.org", 80, "/maven2/com/x/lib/1.0/lib-1.0.jar"), Some(("maven", "com.x:lib".into(), "1.0".into())));
        assert_eq!(r.asks("registry.npmjs.org", 80, "/left-pad").unwrap().1, "left-pad");
        assert_eq!(*r.plain().borrow(), [80, 8081].into());
        assert!(r.places().borrow().contains("[\"nexus.corp.test\",8081]") && r.places().borrow().contains("[\"pypi.org\",80]"));

        r.allow(id(&r, "nexus.corp.test"), true).unwrap();
        assert_eq!(r.asks("nexus.corp.test", 8081, jar), None);
        assert!(!r.places().borrow().contains("nexus"));
        r.store.set("require_https", 0).unwrap();
        r.refresh().unwrap();
        assert!(!r.places().borrow().contains(",80]"), "then nobody has to hand them over");
        assert!(r.plain().borrow().is_empty());
    }
}

//! Signatures of publishers over their files, such as those of Maven.
//!
//! A signature alone says little, since anyone can make a key and hand it to a key server. So the key that a publisher
//! used first is remembered, and another one is for the person to judge. Large groups have many people who release, so a
//! package that is new to us may bring a new key. One that we know may only use its own keys or the first one of its group.

use crate::{
    Error,
    body::{Failure, Seal},
    engine::Engine,
    now,
    site::Site,
};
use bytes::Bytes;
use guardian_core::{
    DAY, Date, Reason,
    store::{Checked, Listing as Stored},
};
use guardian_pgp::{Key, Problem, Signature, Verifier};
use guardian_registry::Algorithm;
use http::StatusCode;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Each has keys that the other lacks, and one leaves out until when a key is valid. So both are asked.
const SERVERS: [&str; 2] = ["keys.openpgp.org", "keyserver.ubuntu.com"];
/// How long a key is kept before we ask whether it was revoked.
const KEPT: i64 = 7 * DAY;

/// Keys by the id that was looked for, and until when they count.
type Known = HashMap<String, (i64, Arc<Vec<Key>>)>;

/// Keys that were read already, since checking what a key says about itself takes a moment.
#[derive(Default)]
pub struct Signers {
    keys: Mutex<Known>,
    /// An install asks for hundreds of files with the same key at once.
    turn: tokio::sync::Mutex<()>,
    /// Two files with different keys must not both be the first.
    first: Mutex<()>,
}

/// What is known about a signature before the file was read.
pub enum Found {
    /// Nobody signed it, or nobody can check it.
    Nothing,
    Signed(Box<Signed>),
}

pub struct Signed {
    verifier: Verifier,
    /// Every copy we have of the key. One server may leave out what another one knows, such as that it was revoked.
    copies: Vec<Key>,
    fingerprint: String,
    /// Whether only other keys signed this package before.
    stranger: bool,
    /// Whether this key signed the package before.
    known: bool,
    /// The signature is old-fashioned, and the person did not say that such a one counts.
    refused: bool,
}

impl Found {
    /// What speaks against using the file, for people who want only signed ones.
    pub fn doubt(&self) -> Option<Reason> {
        match self {
            Self::Nothing => Some(Reason::Unsigned),
            Self::Signed(s) if s.refused => Some(Reason::Unsigned),
            Self::Signed(s) if s.stranger => Some(Reason::OtherSigner { key: s.fingerprint.clone() }),
            Self::Signed(_) => None,
        }
    }
}

impl Signers {
    pub fn clear(&self) {
        self.lock().clear();
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Known> {
        self.keys.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Finds the signature of a file and the key that made it.
    pub async fn find(&self, engine: &Engine, site: &Site, path: &str, package: &str) -> Result<Found, Error> {
        let Some(asc) = engine.small(site, path).await? else { return Ok(Found::Nothing) };
        let signatures = match Signature::parse(&asc) {
            Ok(all) => all,
            Err(e) => {
                guardian_log::info!(package, path, "the signature cannot be used: {e}");
                return Ok(Found::Nothing);
            }
        };
        let before = engine.store.signers(site.eco.id(), package)?;
        let group = engine.store.signers(site.eco.id(), &site.eco.publisher(package))?;
        let (mut best, mut problem) = (None, Problem::NoKey.to_string());
        for s in &signatures {
            let Some(id) = s.issuer_fingerprint().map(|f| f.to_string()).or_else(|| s.key_id().map(|k| k.to_string())) else { continue };
            let verifier = match Verifier::new(s) {
                Ok(v) => v,
                Err(e) => {
                    problem = e.to_string();
                    continue;
                }
            };
            let keys = self.keys(engine, &id).await?;
            let known = |k: &&Key| before.iter().chain(&group).any(|b| *b == k.fingerprint().to_string());
            let fits = || keys.iter().filter(|k| k.matches(s));
            // Anyone can publish a key that claims the parts of another one, so the one from before comes first.
            let Some(key) = fits().find(known).or_else(|| fits().next()) else { continue };
            let stranger = !before.is_empty() && !known(&key);
            let old = key.old(s).filter(|_| !engine.store.policy().old_signatures);
            if let Some(why) = old {
                guardian_log::info!(package, path, "the signature does not count: {}", Problem::Weak(why));
            }
            let refused = old.is_some();
            // One that counts before an old one, and then one by a key that we know.
            if best.as_ref().is_none_or(|b: &Signed| (refused, stranger) < (b.refused, b.stranger)) {
                let copies = keys.iter().filter(|k| k.fingerprint() == key.fingerprint()).cloned().collect();
                best = Some(Signed {
                    verifier,
                    copies,
                    fingerprint: key.fingerprint().to_string(),
                    stranger,
                    known: before.contains(&key.fingerprint().to_string()),
                    refused,
                });
            }
        }
        if best.is_none() {
            guardian_log::info!(package, path, "the signature cannot be checked: {problem}");
        }
        Ok(best.map_or(Found::Nothing, |s| Found::Signed(Box::new(s))))
    }

    async fn keys(&self, engine: &Engine, id: &str) -> Result<Arc<Vec<Key>>, Error> {
        let known = || self.lock().get(id).filter(|(until, _)| *until > now()).map(|(_, k)| k.clone());
        if let Some(k) = known() {
            return Ok(k);
        }
        let _turn = self.turn.lock().await;
        if let Some(k) = known() {
            return Ok(k);
        }
        let [a, b] = SERVERS;
        let (a, b) = tokio::join!(ask(engine, a, id), ask(engine, b, id));
        let mut keys = Vec::new();
        let mut until = now() + KEPT;
        tokio::task::block_in_place(|| {
            for (body, fresh) in [&a, &b].into_iter().flatten() {
                until = until.min(*fresh);
                keys.extend(Key::parse(body));
            }
            // So that a copy from another file of the same install finds them.
            engine.store.flush();
        });
        if keys.is_empty()
            && let Some(e) = a.as_ref().err().or(b.as_ref().err())
        {
            return Err(format!("the key {id} could not be looked up: {e}").into());
        }
        if a.is_err() || b.is_err() {
            // The other one may know that the key was revoked.
            until = until.min(now() + 600);
        }
        let keys = Arc::new(keys);
        let mut all = self.lock();
        if all.len() >= 256 {
            all.clear();
        }
        all.insert(id.to_owned(), (until, keys.clone()));
        Ok(keys)
    }
}

/// What one server has, and until when that counts. Empty if it does not know the key.
async fn ask(engine: &Engine, server: &str, id: &str) -> Result<(Vec<u8>, i64), Error> {
    let name = format!("key|{server}|{id}");
    let kept = tokio::task::block_in_place(|| engine.store.listing(&name))?;
    if let Some(k) = kept.as_ref().filter(|k| k.fresh_until > now()) {
        return Ok((k.body.clone(), k.fresh_until));
    }
    let path = match (server, id.len()) {
        ("keys.openpgp.org", 40) => format!("/vks/v1/by-fingerprint/{id}"),
        ("keys.openpgp.org", _) => format!("/vks/v1/by-keyid/{id}"),
        _ => format!("/pks/lookup?op=get&options=mr&search=0x{id}"),
    };
    let answer = tokio::time::timeout(Duration::from_secs(15), engine.fetch_small(&format!("https://{server}{path}"))).await;
    match answer {
        Ok(Ok((status, body))) if status == StatusCode::OK || status == StatusCode::NOT_FOUND => {
            let found = status == StatusCode::OK;
            let (body, fresh_until) = (if found { body.to_vec() } else { Vec::new() }, now() + if found { KEPT } else { 3600 });
            engine.store.save_listing(&name, Stored { etag: None, modified: None, gzip: false, fresh_until, body: body.clone() }, now());
            Ok((body, fresh_until))
        }
        // An older answer is better than none, and is looked at again soon.
        _ if let Some(k) = kept => Ok((k.body, now() + 600)),
        Ok(Ok((status, _))) => Err(format!("{server} answered {status}").into()),
        Ok(Err(e)) => Err(format!("{server} cannot be reached: {e}").into()),
        Err(_) => Err(format!("{server} takes too long").into()),
    }
}

/// Checks the signature while the file goes by. What was right once is known by its checksum from then on.
pub struct Reading {
    pub signed: Signed,
    pub sum: aws_lc_rs::digest::Context,
    pub engine: Arc<Engine>,
    pub source: String,
    pub eco: &'static dyn guardian_registry::Ecosystem,
    pub package: String,
    pub version: String,
    pub file: String,
    pub date: Date,
}

impl Seal for Reading {
    fn update(&mut self, data: &Bytes) {
        self.signed.verifier.update(data);
        self.sum.update(data);
    }

    fn finish(self: Box<Self>) -> Result<(), Failure> {
        let store = &self.engine.store;
        let Signed { verifier, copies, known, refused, .. } = self.signed;
        match verifier.finish(&copies) {
            // It was let through without needing a signature. A wrong one is still noticed, but this one proves too
            // little to remember the key or to call the file signed.
            Ok(_) if refused => Ok(()),
            Ok(key) => {
                if !known && let Some(refused) = learn(&self.engine, self.eco, &self.package, &self.version, &key.to_string()) {
                    return refused;
                }
                let digest = Some((Algorithm::Sha256, self.sum.finish().as_ref().to_vec()));
                store.remember_checked(
                    &self.source,
                    &self.package,
                    &self.file,
                    Checked { version: self.version, date: self.date, digest, signed: true },
                );
                Ok(())
            }
            Err(Problem::Wrong) => Err(Failure { result: Reason::BadSignature.id(), detail: "signature".into() }),
            // An old key, or one that was taken back. That says nothing against the file itself, so a person can allow it.
            Err(_) if !store.policy().needs_signature(self.eco.id(), &self.package, &self.version, now()) => Ok(()),
            Err(e) => Err(Failure { result: Reason::Unsigned.id(), detail: e.to_string() }),
        }
    }
}

/// Remembers a key that did not sign this package before. An answer means that the file is not to be remembered.
fn learn(engine: &Engine, eco: &dyn guardian_registry::Ecosystem, package: &str, version: &str, key: &str) -> Option<Result<(), Failure>> {
    let (store, group) = (&engine.store, eco.publisher(package));
    let _one = engine.signers.first.lock().unwrap_or_else(|e| e.into_inner());
    // What others learned while this file was read.
    store.flush();
    let signers = |who: &str| store.signers(eco.id(), who).unwrap_or_default();
    let (own, all) = (signers(package), signers(&group));
    let stranger = !own.is_empty() && !own.iter().chain(&all).any(|k| k == key);
    let policy = store.policy();
    if stranger && !policy.is_approved(eco.id(), package, version, now()) {
        // With a rule for all versions it still comes through. But nobody looked at this key, so it stays unknown.
        let needed = policy.needs_signature(eco.id(), package, version, now());
        return Some(if needed {
            Err(Failure { result: Reason::OtherSigner { key: String::new() }.id(), detail: key.to_owned() })
        } else {
            Ok(())
        });
    }
    store.remember_signer(eco.id(), package, key, now());
    // A later key counts only for its own package. Else a new package could bring in a key for all the others.
    if all.is_empty() && !stranger {
        store.remember_signer(eco.id(), &group, key, now());
    }
    store.flush();
    None
}

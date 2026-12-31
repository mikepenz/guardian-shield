//! Which registries have a mirror, and the logins for them.
//!
//! The database knows the address and the kind of login. The secret itself is only in the keychain, together with the
//! server it was entered for, so it can never be sent to another one.

use crate::shown::shown;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use guardian_core::Store;
use guardian_proxy::{Engine, Error, Mirror};
use guardian_registry::{ALL, Registry};
use security_framework::os::macos::keychain::SecKeychain;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// How someone wants to sign in.
#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Login {
    /// The way that is saved already.
    Keep,
    None,
    Token {
        token: Hidden,
    },
    Password {
        user: String,
        password: Hidden,
    },
}

/// Text that never gets into a log.
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub struct Hidden(String);

impl Hidden {
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Hidden {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(hidden)")
    }
}

/// What the database knows about a mirror.
#[derive(Deserialize, Serialize, Default)]
struct Saved {
    url: String,
    /// `none`, `token` or `password`.
    login: String,
    user: String,
}

/// What the keychain knows about it.
#[derive(Deserialize, Serialize)]
struct Secret {
    host: String,
    /// The complete `Authorization` header.
    header: Hidden,
}

pub trait Secrets: Send + Sync {
    fn get(&self, registry: &str) -> Result<Option<Vec<u8>>, Error>;
    fn set(&self, registry: &str, secret: &[u8]) -> Result<(), Error>;
    fn delete(&self, registry: &str) -> Result<(), Error>;
}

/// The keychain of the Mac itself. The one of a person is closed for a background service. Entries go by a name of ours.
pub struct Keychain(pub PathBuf, pub &'static str);

impl Keychain {
    const NOT_FOUND: i32 = -25300;

    pub fn system() -> Self {
        Self::named(guardian_setup::service::MIRROR_LOGIN)
    }

    pub fn named(name: &'static str) -> Self {
        Self("/Library/Keychains/System.keychain".into(), name)
    }

    fn with<T>(&self, f: impl FnOnce(&SecKeychain) -> security_framework::base::Result<T>) -> Result<Option<T>, Error> {
        // Nobody could answer a question that a service asks. It has to fail instead of waiting forever.
        let _quiet = SecKeychain::disable_user_interaction()?;
        match f(&SecKeychain::open(&self.0)?) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.code() == Self::NOT_FOUND => Ok(None),
            Err(e) => Err(format!("the keychain refused: {e}").into()),
        }
    }
}

impl Secrets for Keychain {
    fn get(&self, registry: &str) -> Result<Option<Vec<u8>>, Error> {
        self.with(|k| k.find_generic_password(self.1, registry).map(|(secret, _)| secret.to_vec()))
    }
    fn set(&self, registry: &str, secret: &[u8]) -> Result<(), Error> {
        // A new entry belongs to this program, whoever made the one before.
        self.delete(registry)?;
        self.with(|k| k.add_generic_password(self.1, registry, secret)).map(drop)
    }
    fn delete(&self, registry: &str) -> Result<(), Error> {
        self.with(|k| k.find_generic_password(self.1, registry).map(|(_, item)| item.delete())).map(drop)
    }
}

pub struct Mirrors {
    store: Arc<Store>,
    engine: Arc<Engine>,
    secrets: Box<dyn Secrets>,
    /// Why a mirror cannot sign in, by registry. Also keeps two changes from happening at once.
    errors: Mutex<HashMap<&'static str, String>>,
}

fn key(registry: &str) -> String {
    format!("mirror {registry}")
}

fn saved(store: &Store, registry: &str) -> Result<Option<Saved>, Error> {
    Ok(store.state(&key(registry))?.filter(|s| !s.is_empty()).map(|s| serde_json::from_str(&s)).transpose()?)
}

fn registries() -> impl Iterator<Item = (&'static str, &'static Registry)> {
    ALL.iter().flat_map(|e| e.registries().iter().map(|r| (e.id(), r)))
}

/// The registries that have a mirror, for everyone who asks.
pub fn list(store: &Store) -> Result<Vec<Value>, Error> {
    let mut all = Vec::new();
    for (_, r) in registries() {
        if let Some(s) = saved(store, r.hosts[0])? {
            all.push(json!({ "name": r.name, "registry": r.hosts[0], "url": s.url }));
        }
    }
    Ok(all)
}

impl Mirrors {
    /// Puts every saved mirror into use.
    pub fn open(store: Arc<Store>, engine: Arc<Engine>, secrets: Box<dyn Secrets>) -> Result<Self, Error> {
        let mut errors = HashMap::new();
        for (_, r) in registries() {
            let registry = r.hosts[0];
            let Some(s) = saved(&store, registry)? else { continue };
            let login = match s.login.as_str() {
                "none" => Ok(None),
                _ => read(&*secrets, registry, &Mirror::new(&s.url, None)?).map(Some),
            };
            // Without its login the mirror refuses, and so do we. Going to the public registry instead could bring in
            // a stranger's package with the name of a private one.
            let login = login.unwrap_or_else(|e| {
                guardian_log::warn!(registry, "a mirror has no login: {e}");
                errors.insert(registry, e.to_string());
                None
            });
            engine.set_mirror(registry, Some(Mirror::new(&s.url, login.as_deref())?))?;
        }
        Ok(Self { store, engine, secrets, errors: errors.into() })
    }

    /// Every registry of the kinds that are shown, and every one that has a mirror, for the app.
    pub fn all(&self) -> Result<Value, Error> {
        let kinds: Vec<_> = shown(&self.store)?.iter().map(|e| e.id()).collect();
        let errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        let row = |(eco, r): (&str, &Registry)| -> Result<Value, Error> {
            let s = saved(&self.store, r.hosts[0])?;
            let url = s.as_ref().map(|s| s.url.clone());
            let s = s.unwrap_or_else(|| Saved { login: "none".into(), ..Default::default() });
            Ok(
                json!({ "ecosystem": eco, "registry": r.hosts[0], "name": r.name, "url": url, "login": s.login, "user": s.user, "error": errors.get(r.hosts[0]) }),
            )
        };
        let mut rows = Vec::new();
        for (eco, r) in registries() {
            if kinds.contains(&eco) || saved(&self.store, r.hosts[0])?.is_some() {
                rows.push(row((eco, r))?);
            }
        }
        Ok(rows.into())
    }

    /// Without an address, the public registry is used again.
    pub fn set(&self, registry: &str, url: Option<&str>, login: Login) -> Result<(), Error> {
        let (eco, known) = registries().find(|(_, r)| r.hosts[0] == registry).ok_or("this registry cannot have a mirror")?;
        let mut errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        let registry = known.hosts[0];
        let Some(url) = url.map(|u| u.trim().trim_end_matches('/')) else {
            self.store.set_rule(&key(registry), "", "mirror", &format!("{}: the public registry again", known.name))?;
            self.engine.set_mirror(registry, None)?;
            self.store.forget_files(eco, known.hosts)?;
            errors.remove(registry);
            return self.secrets.delete(registry);
        };
        let plain = Mirror::new(url, None)?;
        let before = saved(&self.store, registry)?.unwrap_or_default();
        let (header, saved) = match login {
            Login::Keep if matches!(before.login.as_str(), "token" | "password") => {
                (Some(read(&*self.secrets, registry, &plain)?), Saved { url: url.into(), ..before })
            }
            Login::Keep | Login::None => (None, Saved { url: url.into(), login: "none".into(), user: String::new() }),
            Login::Token { token } => {
                (Some(bearer(token.0.trim())?), Saved { url: url.into(), login: "token".into(), user: String::new() })
            }
            Login::Password { user, password } => {
                (Some(basic(user.trim(), &password.0)?), Saved { url: url.into(), login: "password".into(), user: user.trim().into() })
            }
        };
        // Everything is checked before anything changes.
        let mirror = Mirror::new(url, header.as_deref())?;
        match header {
            Some(header) => {
                self.secrets.set(registry, &serde_json::to_vec(&Secret { host: plain.server().into(), header: Hidden(header) })?)?
            }
            None => self.secrets.delete(registry)?,
        }
        let how = match saved.login.as_str() {
            "token" => "with a token",
            "password" => "with a password",
            _ => "without a login",
        };
        self.store.set_rule(&key(registry), &serde_json::to_string(&saved)?, "mirror", &format!("{}: {url}, {how}", known.name))?;
        self.engine.set_mirror(registry, Some(mirror))?;
        self.store.forget_files(eco, known.hosts)?;
        errors.remove(registry);
        Ok(())
    }

    /// What is wrong with a mirror, if it can be told by asking for its address.
    pub async fn problem(&self, registry: &str) -> Option<String> {
        match tokio::time::timeout(Duration::from_secs(10), self.engine.try_mirror(registry)).await {
            Ok(answer) => answer.err().map(|e| e.to_string()),
            Err(_) => Some("the mirror did not answer".into()),
        }
    }
}

/// The login for a mirror, if it was entered for this server.
fn read(secrets: &dyn Secrets, registry: &str, mirror: &Mirror) -> Result<String, Error> {
    let secret: Secret =
        serde_json::from_slice(&secrets.get(registry)?.ok_or("The saved login is gone from the keychain. Enter it again.")?)
            .map_err(|_| "The saved login cannot be read. Enter it again.")?;
    if !secret.host.eq_ignore_ascii_case(mirror.server()) {
        return Err("The saved login is for another server. Enter it again.".into());
    }
    Ok(secret.header.0)
}

fn bearer(token: &str) -> Result<String, Error> {
    if token.is_empty() {
        return Err("The token is empty".into());
    }
    // Some servers hand out the token with the word in front of it.
    Ok(if token.starts_with("Bearer ") || token.starts_with("Basic ") { token.to_owned() } else { format!("Bearer {token}") })
}

fn basic(user: &str, password: &str) -> Result<String, Error> {
    if user.is_empty() || user.contains(':') || password.is_empty() {
        return Err("A user name without a colon and a password are needed".into());
    }
    Ok(format!("Basic {}", STANDARD.encode(format!("{user}:{password}"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_proxy::Upstream;

    #[derive(Default, Clone)]
    struct Memory(Arc<Mutex<HashMap<String, Vec<u8>>>>);

    impl Secrets for Memory {
        fn get(&self, registry: &str) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.0.lock().unwrap().get(registry).cloned())
        }
        fn set(&self, registry: &str, secret: &[u8]) -> Result<(), Error> {
            self.0.lock().unwrap().insert(registry.into(), secret.into());
            Ok(())
        }
        fn delete(&self, registry: &str) -> Result<(), Error> {
            self.0.lock().unwrap().remove(registry);
            Ok(())
        }
    }

    const NPM: &str = "registry.npmjs.org";
    const URL: &str = "https://nexus.example.com/npm";

    #[test]
    fn a_login_stays_with_its_server_and_out_of_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("t.db")).unwrap());
        let vault = Memory::default();
        let open = || Mirrors::open(store.clone(), Engine::new(store.clone(), Upstream::new().unwrap()), Box::new(vault.clone())).unwrap();
        let row = |m: &Mirrors| m.all().unwrap().as_array().unwrap().iter().find(|r| r["registry"] == NPM).unwrap().clone();
        let token = || Login::Token { token: Hidden("s3cret".into()) };

        let m = open();
        assert!(row(&m)["url"].is_null() && list(&store).unwrap().is_empty());
        for (url, login) in [
            ("http://nexus.example.com", token()),
            ("https://a:b@nexus.example.com", token()),
            (URL, Login::Token { token: Hidden(" ".into()) }),
            (URL, Login::Token { token: Hidden("a\nb".into()) }),
            (URL, Login::Password { user: "a:b".into(), password: Hidden("x".into()) }),
        ] {
            assert!(m.set(NPM, Some(url), login).is_err(), "{url}");
        }
        assert!(row(&m)["url"].is_null() && vault.0.lock().unwrap().is_empty(), "a refused change changes nothing");

        m.set(NPM, Some(&format!(" {URL}/ ")), token()).unwrap();
        // Another path on the same server may use it, another server may not.
        m.set(NPM, Some("https://NEXUS.example.com/other"), Login::Keep).unwrap();
        assert!(m.set(NPM, Some("https://evil.example.com/npm"), Login::Keep).is_err());
        let after = row(&open());
        assert_eq!(
            (after["url"].as_str(), after["login"].as_str(), after["error"].is_null()),
            (Some("https://NEXUS.example.com/other"), Some("token"), true)
        );

        m.set("pypi.org", Some(URL), Login::Password { user: "me".into(), password: Hidden("s3cret".into()) }).unwrap();
        assert!(String::from_utf8(vault.get("pypi.org").unwrap().unwrap()).unwrap().contains("Basic bWU6czNjcmV0"));
        store.flush();
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.windows(6).any(|w| w == b"s3cret") && !bytes.windows(12).any(|w| w == b"bWU6czNjcmV0"));
        }
        assert!(!format!("{:?}", token()).contains("s3cret"));

        // A changed address in the database gets no login.
        store.set_state(&key("pypi.org"), r#"{"url":"https://evil.example.com","login":"password","user":"me"}"#).unwrap();
        assert!(
            open().all().unwrap().as_array().unwrap().iter().any(|r| r["error"].as_str().is_some_and(|e| e.contains("another server")))
        );

        m.set(NPM, None, Login::Keep).unwrap();
        assert!(row(&open())["url"].is_null() && vault.get(NPM).unwrap().is_none());
    }

    /// Needs a keychain made for it: `TEST_KEYCHAIN=<file> cargo test -p guardiand keychain -- --ignored`
    #[test]
    #[ignore = "needs a keychain of its own"]
    fn the_keychain_keeps_changes_and_forgets() {
        let k = Keychain(std::env::var_os("TEST_KEYCHAIN").unwrap().into(), "Guardian Shield test");
        assert!(k.get(NPM).unwrap().is_none());
        k.delete(NPM).unwrap();
        k.set(NPM, b"one").unwrap();
        k.set(NPM, b"two").unwrap();
        assert_eq!(k.get(NPM).unwrap().unwrap(), b"two");
        assert!(k.get("pypi.org").unwrap().is_none());
        k.delete(NPM).unwrap();
        assert!(k.get(NPM).unwrap().is_none());
    }
}

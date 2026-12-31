//! What a person let through. The service publishes it as fingerprints in a file that only it can write, so no program
//! of the person can add one, and the check needs no connection to read it.

use crate::Finding;
use aws_lc_rs::hmac;
use serde::Deserialize;
use std::{collections::HashSet, path::Path};

#[derive(Deserialize)]
struct Published {
    salt: String,
    allowed: Vec<String>,
    /// Whether definitions that do not pin one version are stopped. A service that does not say so yet means yes.
    #[serde(default = "yes")]
    pinned: bool,
}

fn yes() -> bool {
    true
}

pub struct Allowed {
    key: hmac::Key,
    ids: HashSet<String>,
    /// Whether what does not pin one version stops a commit.
    pub pinned: bool,
}

/// The fingerprints of one finding: as it stands in this file, and wherever it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Ids {
    pub here: String,
    pub anywhere: String,
}

impl Allowed {
    /// Nothing if the service has not published it.
    pub fn read(file: &Path) -> Option<Self> {
        let published: Published = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        (published.salt.len() >= 32).then(|| Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, published.salt.as_bytes()),
            ids: published.allowed.into_iter().collect(),
            pinned: published.pinned,
        })
    }

    pub fn ids(&self, repository: &str, finding: &Finding) -> Ids {
        let id = |parts: &[&str]| hmac::sign(&self.key, parts.join("\0").as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Ids { here: id(&["here", repository, &finding.file, &finding.secret]), anywhere: id(&["anywhere", &finding.secret]) }
    }

    pub fn has(&self, ids: &Ids) -> bool {
        self.ids.contains(&ids.here) || self.ids.contains(&ids.anywhere)
    }
}

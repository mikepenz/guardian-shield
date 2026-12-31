//! Where a request goes: a public registry, or a repository that a person added. The engine treats both the same, and
//! everything that differs is in here.

use guardian_registry::{Address, Ecosystem, Request, by_id, classify, classify_below, from_root, to_root};
use std::sync::Arc;

/// A repository that a person added.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    pub ecosystem: String,
    pub address: Address,
    /// Whether new versions have to wait here too.
    pub waits: bool,
}

#[derive(Clone)]
pub struct Site {
    pub eco: &'static dyn Ecosystem,
    /// As it stands in an address, with the port if it is not the usual one.
    pub host: Arc<str>,
    own: Option<Arc<(Own, String)>>,
    /// The address of our own server, for a tool that asked there. Links in documents have to lead back to it.
    at: Option<Arc<str>>,
}

impl Site {
    pub fn public(eco: &'static dyn Ecosystem, host: &'static str) -> Self {
        Self { eco, host: host.into(), own: None, at: None }
    }
    /// As asked for at our own server, whose address this is.
    pub fn at(self, address: &str) -> Self {
        Self { at: Some(address.into()), ..self }
    }
    /// The address of our own server, if that is where was asked.
    pub fn address(&self) -> Option<&str> {
        self.at.as_deref()
    }
    /// A document as a tool that asked at our own server has to see it, unless it stays as it is.
    pub fn relink(&self, body: &[u8]) -> Option<Vec<u8>> {
        let at = self.address()?;
        self.eco.relink(body, &|url| crate::local::moved(at, url))
    }
    /// Nothing for an ecosystem that we do not know.
    pub fn own(own: Own) -> Option<Self> {
        let (host, source) = (own.address.authority(), own.address.to_string());
        Some(Self { eco: by_id(&own.ecosystem)?, host: host.into(), own: Some(Arc::new((own, source))), at: None })
    }

    pub fn is_own(&self) -> bool {
        self.own.is_some()
    }
    pub fn waits(&self) -> bool {
        self.own.as_ref().is_none_or(|o| o.0.waits)
    }
    fn base(&self) -> Option<&str> {
        self.own.as_ref().map(|o| o.0.address.path.as_str())
    }

    /// The path under which we know a file, if the host serves it under several.
    pub fn usual_path(&self, path: &str) -> Option<String> {
        if self.is_own() { None } else { self.eco.usual_path(&self.host, path) }
    }
    pub fn refuses(&self, path: &str) -> bool {
        !self.is_own() && self.eco.refuses(&self.host, path)
    }
    pub fn classify(&self, path: &str) -> Request {
        match self.base() {
            Some(base) => classify_below(self.eco, base, path),
            None => classify(self.eco, &self.host, path),
        }
    }
    pub fn constant(&self, path: &str) -> Option<&'static str> {
        if self.is_own() { None } else { self.eco.constant(&self.host, path) }
    }
    /// Host and path of the listing of a package.
    pub fn listing_url(&self, package: &str) -> Option<(Arc<str>, String)> {
        let (host, path) = self.eco.listing_url(package)?;
        match self.base() {
            Some(base) => Some((self.host.clone(), from_root(self.eco, base, &path)?)),
            None => Some((host.into(), path)),
        }
    }
    pub fn probe_path(&self, path: &str, package: &str, version: &str) -> Option<String> {
        match self.base() {
            Some(base) => from_root(self.eco, base, &self.eco.probe_path(&to_root(self.eco, base, path)?, package, version)?),
            None => self.eco.probe_path(path, package, version),
        }
    }
    /// Where dates belong to that were looked up here.
    pub fn source(&self) -> &str {
        self.own.as_ref().map_or(&self.host, |o| &o.1)
    }
    /// Where checked files belong to. All public hosts of an ecosystem have the same files. Another repository can have
    /// a different file with the same name.
    pub fn files(&self) -> &str {
        self.own.as_ref().map_or(self.eco.id(), |o| &o.1)
    }
}

/// The repositories that a person added, by host.
#[derive(Default)]
pub struct Sites(Vec<Site>);

impl Sites {
    pub fn new(all: Vec<Own>) -> Self {
        let mut sites: Vec<Site> = all.into_iter().filter_map(Site::own).collect();
        // The most specific address first, for servers with several repositories.
        sites.sort_by_key(|s| std::cmp::Reverse(s.base().map_or(0, str::len)));
        Self(sites)
    }
    pub fn has(&self, host: &str) -> bool {
        self.0.iter().any(|s| s.host.eq_ignore_ascii_case(host))
    }
    pub fn ecosystem(&self, host: &str) -> Option<&'static str> {
        self.0.iter().find(|s| s.host.eq_ignore_ascii_case(host)).map(|s| s.eco.id())
    }
    /// Who a path belongs to, and nothing for the other pages of such a server.
    pub fn find(&self, host: &str, path: &str) -> Option<&Site> {
        let mut here = self.0.iter().filter(|s| s.host.eq_ignore_ascii_case(host));
        // On a server with packages, a path that can be read in two ways could lead to one.
        let plain = path.split(['?', '#']).next().and_then(guardian_registry::plain);
        let Some(plain) = plain else {
            return here.clone().find(|s| s.base().is_some_and(|b| path.starts_with(b))).or_else(|| here.next());
        };
        // Files can be outside of the address, next to it. Then their name tells what they are.
        here.clone()
            .find(|s| s.base().is_some_and(|b| path.starts_with(b) || plain.starts_with(b)))
            .or_else(|| here.find(|s| matches!(s.classify(path), Request::Artifact { .. })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(ecosystem: &str, address: &str) -> Own {
        Own { ecosystem: ecosystem.into(), address: Address::parse(address).unwrap(), waits: true }
    }

    #[test]
    fn finds_packages_below_any_address() {
        let sites = Sites::new(vec![
            own("npm", "https://n.test/repository/npm"),
            own("maven", "https://n.test/repository/maven/"),
            own("maven", "https://n.test/repository/maven/inner"),
            own("pypi", "https://n.test/repository/py/simple"),
            own("cargo", "https://c.test:8443/index"),
            own("npm", "https://10.0.0.12/npm"),
            own("npm", "https://[FD00:0::12]:8443/npm"),
            own("gone", "https://n.test/"),
        ]);
        let what = |host: &str, path: &str| sites.find(host, path).map(|s| (s.eco.id(), s.classify(path)));
        let artifact = |package: &str, version: &str, file: &str| Request::Artifact {
            package: package.into(),
            version: version.into(),
            file: file.into(),
        };
        let listing = |package: &str| Request::Listing { package: package.into(), checksum: None };
        for (host, path, expected) in [
            ("N.test", "/repository/npm/@a%2fb", Some(("npm", listing("@a/b")))),
            ("n.test", "/repository/npm/a/-/a-1.0.0.tgz", Some(("npm", artifact("a", "1.0.0", "a-1.0.0.tgz")))),
            ("n.test", "/repository/maven/com/x/lib/1.0/lib-1.0.jar", Some(("maven", artifact("com.x:lib", "1.0", "lib-1.0.jar")))),
            ("n.test", "/repository/maven/inner/com/x/lib/1.0/lib-1.0.jar", Some(("maven", artifact("com.x:lib", "1.0", "lib-1.0.jar")))),
            ("n.test", "/repository/py/simple/a/", Some(("pypi", listing("a")))),
            (
                "n.test",
                "/repository/py/packages/a/1.0/a-1.0-py3-none-any.whl",
                Some(("pypi", artifact("a", "1.0", "a-1.0-py3-none-any.whl"))),
            ),
            ("c.test:8443", "/index/se/rd/serde", Some(("cargo", listing("serde")))),
            ("c.test:8443", "/index/config.json", Some(("cargo", Request::Other))),
            ("c.test", "/index/se/rd/serde", None),
            ("10.0.0.12", "/npm/a", Some(("npm", listing("a")))),
            ("[fd00::12]:8443", "/npm/a", Some(("npm", listing("a")))),
            ("n.test", "/", None),
            ("n.test", "/service/rest/health", None),
            // Servers may read this differently than we do.
            ("c.test:8443", "/%69ndex/se/rd/serde", Some(("cargo", Request::Unrecognized))),
            ("c.test:8443", "//index/se/rd/serde", Some(("cargo", Request::Unrecognized))),
            ("c.test:8443", "/./index/se/rd/serde", Some(("cargo", Request::Unrecognized))),
            ("c.test:8443", "/x/../index/se/rd/serde", Some(("cargo", Request::Unrecognized))),
            ("n.test", "/repository/npm/%2e%2e/secret", Some(("npm", Request::Unrecognized))),
        ] {
            assert_eq!(what(host, path), expected, "{path}");
        }
        let maven = sites.find("n.test", "/repository/maven/x").unwrap();
        assert_eq!(
            maven.probe_path("/repository/maven/com/x/lib/maven-metadata.xml", "com.x:lib", "2.0").unwrap(),
            "/repository/maven/com/x/lib/2.0/lib-2.0.pom"
        );
        let npm = sites.find("n.test", "/repository/npm/a").unwrap();
        assert_eq!(npm.listing_url("@a/b").unwrap().1, "/repository/npm/@a%2fb");
        assert_ne!(npm.files(), Site::public(npm.eco, "registry.npmjs.org").files());
    }
}

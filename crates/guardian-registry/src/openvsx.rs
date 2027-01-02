//! Extensions from Open VSX, the gallery of most editors that are built on VS Code and are not Microsoft's. The same
//! `publisher.name` on the Marketplace can belong to someone else, so the two are ecosystems of their own.
//!
//! OSV keeps its records in the folder of `VSCode` and names the ecosystem `VSCode:https://open-vsx.org`.

use crate::{AddOn, Ecosystem, Listing, Registry, Request, address, text, vsix};
use std::cmp::Ordering;

pub struct OpenVsx;

impl Ecosystem for OpenVsx {
    fn id(&self) -> &'static str {
        "openvsx"
    }
    fn name(&self) -> &'static str {
        "Open VSX"
    }
    fn osv(&self) -> &'static str {
        "VSCode:https://open-vsx.org"
    }
    fn osv_folder(&self) -> &'static str {
        "VSCode"
    }
    fn only_if_used(&self) -> bool {
        true
    }
    fn add_on(&self) -> Option<&'static AddOn> {
        Some(&vsix::ADD_ON)
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &[]
    }
    fn classify(&self, _host: &str, _path: &str) -> Request {
        Request::Other
    }
    fn normalize(&self, package: &str) -> String {
        vsix::normalize(package)
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::semver(a, b)
    }
    fn is_version(&self, version: &str) -> bool {
        vsix::is_version(version)
    }
    fn page(&self, package: &str, version: &str) -> String {
        match package.split_once('.') {
            Some((publisher, name)) => address("https://open-vsx.org/extension", &[publisher, name, version]),
            None => address("https://open-vsx.org/extension", &[package]),
        }
    }
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn parse(&self, _body: &[u8]) -> Option<Listing> {
        None
    }
    fn hide(&self, _body: &[u8], _hidden: &[bool]) -> Option<Vec<u8>> {
        None
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_records_lie_with_those_of_vs_code() {
        assert_eq!((OpenVsx.osv_folder(), OpenVsx.osv()), ("VSCode", "VSCode:https://open-vsx.org"));
        assert_eq!(OpenVsx.page("redhat.java", "1.0.0"), "https://open-vsx.org/extension/redhat/java/1.0.0");
        assert_eq!(OpenVsx.page("redhat.java", ""), "https://open-vsx.org/extension/redhat/java");
        assert!(!OpenVsx.passes_through() && OpenVsx.only_if_used());
    }
}

//! Extensions from Open VSX, the gallery of most editors that are built on VS Code and are not Microsoft's. The same
//! `publisher.name` on the Marketplace can belong to someone else, so the two are ecosystems of their own.
//!
//! OSV keeps its records in the folder of `VSCode` and names the ecosystem `VSCode:https://open-vsx.org`.

use crate::{AddOn, Ecosystem, List, Listing, Registry, Request, Warning, address, text, vsix};
use serde::Deserialize;
use serde_json::Value;
use std::cmp::Ordering;

pub struct OpenVsx;

/// What Open VSX itself calls malicious. The repository that has it is under the EPL-2.0.
const CONTROL: List = List {
    key: "control",
    prefix: "OVSX-",
    url: "https://raw.githubusercontent.com/EclipseFdn/publish-extensions/master/extension-control/extensions.json",
    page: "https://github.com/EclipseFdn/publish-extensions/blob/master/extension-control/extensions.json",
    largest: 4 << 20,
    read: malicious,
};

#[derive(Deserialize)]
struct Control {
    malicious: Vec<Value>,
}

/// The names that were taken here can belong to their real owner on the Marketplace, so what is said names Open VSX.
fn malicious(body: &[u8]) -> Option<Vec<Warning>> {
    let control: Control = serde_json::from_slice(body).ok()?;
    let names = control.malicious.iter().filter_map(Value::as_str).filter(|id| vsix::is_id(id));
    let all: Vec<Warning> = names
        .map(|id| Warning {
            package: id.to_owned(),
            versions: Vec::new(),
            malware: true,
            why: "Open VSX lists what it had under this name as malicious.".to_owned(),
        })
        .collect();
    (all.len() * 2 > control.malicious.len()).then_some(all)
}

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
    /// Cursor asks a server of its own for what Open VSX has.
    fn galleries(&self) -> &'static [&'static str] {
        &["open-vsx.org", "marketplace.cursorapi.com"]
    }
    fn warning_lists(&self) -> &'static [List] {
        &[CONTROL]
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
    fn reads_what_it_calls_malicious() {
        let list = br#"{"malicious":["Pub.Bad","pub.worse",7],"deprecated":{"pub.old":true},"search":[]}"#;
        let found: Vec<_> = malicious(list).unwrap().into_iter().map(|w| (w.package, w.malware, w.versions.len())).collect();
        assert_eq!(found, [("Pub.Bad".to_owned(), true, 0), ("pub.worse".to_owned(), true, 0)]);
        for other in [&b""[..], b"[]", b"{}", br#"{"malicious":[]}"#, br#"{"malicious":{"a.b":true}}"#, br#"{"malicious":[1,2,"a.b"]}"#] {
            assert!(malicious(other).is_none(), "{other:?}");
        }
    }

    #[test]
    fn its_records_lie_with_those_of_vs_code() {
        assert_eq!((OpenVsx.osv_folder(), OpenVsx.osv()), ("VSCode", "VSCode:https://open-vsx.org"));
        assert_eq!(OpenVsx.page("redhat.java", "1.0.0"), "https://open-vsx.org/extension/redhat/java/1.0.0");
        assert_eq!(OpenVsx.page("redhat.java", ""), "https://open-vsx.org/extension/redhat/java");
        assert!(!OpenVsx.passes_through() && OpenVsx.only_if_used());
    }
}

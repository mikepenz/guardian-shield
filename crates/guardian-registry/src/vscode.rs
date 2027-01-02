//! Extensions for VS Code from the Visual Studio Marketplace. Editors download them on their own: nothing of them passes
//! through us. What is installed is compared with what is known afterwards.
//!
//! OSV names the ecosystem `VSCode`, and the one of Open VSX by a suffix to it.

use crate::{AddOn, Ecosystem, Listing, Registry, Request, escaped, text, vsix};
use std::cmp::Ordering;

pub struct VsCode;

impl Ecosystem for VsCode {
    fn id(&self) -> &'static str {
        "vscode"
    }
    fn name(&self) -> &'static str {
        "VS Code"
    }
    fn osv(&self) -> &'static str {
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
    /// The Marketplace shows only the newest version.
    fn page(&self, package: &str, _version: &str) -> String {
        format!("https://marketplace.visualstudio.com/items?itemName={}", escaped(package))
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
    fn knows_the_page_of_an_extension() {
        assert_eq!(VsCode.page("ms-python.python", "1.0.0"), "https://marketplace.visualstudio.com/items?itemName=ms-python.python");
        assert_eq!(VsCode.page("a.b&x=1", ""), "https://marketplace.visualstudio.com/items?itemName=a.b%26x%3D1");
        assert!(!VsCode.passes_through() && VsCode.is_outside("a.b") && VsCode.only_if_used());
        assert_eq!(VsCode.compare("1.10.0", "1.9.0"), Ordering::Greater);
    }
}

//! Plugins of IntelliJ IDEA, Android Studio and the other IDEs of that family, from JetBrains Marketplace. The IDEs
//! download them on their own: nothing of them passes through us. What is installed is compared with what is known
//! afterwards. OSV has no ecosystem for them.
//!
//! A plugin is named by the ID in its `plugin.xml`.

use crate::{AddOn, Ecosystem, Listing, Registry, Request, escaped, text};
use std::cmp::Ordering;

pub struct JetBrains;

const ADD_ON: AddOn = AddOn {
    noun: "plugin",
    remove: "In the IDE, open Settings > Plugins > Installed, choose Uninstall in the menu of the plugin and restart the IDE.",
};

/// The longest version that is read. Old ones are sentences, such as "1.0.8 (Beta), Requires IntelliJ 7".
const LONGEST: usize = 100;

impl Ecosystem for JetBrains {
    fn id(&self) -> &'static str {
        "jetbrains"
    }
    fn name(&self) -> &'static str {
        "JetBrains"
    }
    fn osv(&self) -> &'static str {
        ""
    }
    fn only_if_used(&self) -> bool {
        true
    }
    fn add_on(&self) -> Option<&'static AddOn> {
        Some(&ADD_ON)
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
        package.trim().to_ascii_lowercase()
    }
    /// By the numbers, and then by the text, so that only the very same version counts as equal: a list that names one
    /// build must not stand for another.
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::dotted(a, b).then_with(|| a.cmp(b))
    }
    fn is_version(&self, version: &str) -> bool {
        !version.is_empty() && version.len() <= LONGEST && !version.chars().any(char::is_control)
    }
    fn page(&self, package: &str, _version: &str) -> String {
        format!("https://plugins.jetbrains.com/plugin/index?xmlId={}", escaped(package))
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
    fn only_the_very_same_version_is_equal() {
        assert_eq!(JetBrains.compare("1.10.0", "1.9.0"), Ordering::Greater);
        assert_eq!(JetBrains.compare("1.0.0+231", "1.0.0+231"), Ordering::Equal);
        for (a, b) in [("1.0.0+231", "1.0.0+232"), ("1.0", "1.0.0"), ("v1.0", "1.0"), ("1.1 RC1", "1.1 RC2")] {
            assert_ne!(JetBrains.compare(a, b), Ordering::Equal, "{a} {b}");
        }
        assert!(JetBrains.is_version("1.0.8 (Beta), Requires Intellij 7") && !JetBrains.is_version("1\n"));
        assert_eq!(JetBrains.normalize("Pythonid "), "pythonid");
        assert_eq!(JetBrains.page("macros manager", "1"), "https://plugins.jetbrains.com/plugin/index?xmlId=macros%20manager");
    }
}

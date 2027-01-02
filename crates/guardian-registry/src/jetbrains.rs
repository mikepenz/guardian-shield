//! Plugins of IntelliJ IDEA, Android Studio and the other IDEs of that family, from JetBrains Marketplace. The IDEs
//! download them on their own: nothing of them passes through us. What is installed is compared with what is known
//! afterwards. OSV has no ecosystem for them.
//!
//! A plugin is named by the ID in its `plugin.xml`.

use crate::{AddOn, Ecosystem, List, Listing, Registry, Request, Warning, escaped, text};
use serde_json::Value;
use std::cmp::Ordering;

pub struct JetBrains;

const ADD_ON: AddOn = AddOn {
    noun: "plugin",
    remove: "In the IDE, open Settings > Plugins > Installed, choose Uninstall in the menu of the plugin and restart the IDE.",
};

/// The longest version that is read. Old ones are sentences, such as "1.0.8 (Beta), Requires IntelliJ 7".
const LONGEST: usize = 100;

/// The versions that JetBrains tells its IDEs not to load. No license is stated for the file. Every Mac gets it from
/// JetBrains itself, and we pass nothing of it on.
const BROKEN: List = List {
    key: "broken",
    prefix: "JBBR-",
    url: "https://downloads.marketplace.jetbrains.com/files/brokenPlugins.json",
    page: "https://downloads.marketplace.jetbrains.com/files/brokenPlugins.json",
    largest: 32 << 20,
    read: withdrawn,
};

/// The build that is given as the only one that a withdrawn version still works with. Most entries of the list only say
/// that a version does not work with newer IDEs, which is nothing to warn about.
const NO_BUILD: &str = "200.0";

fn withdrawn(body: &[u8]) -> Option<Vec<Warning>> {
    let entries: Vec<Value> = serde_json::from_slice(body).ok()?;
    let (mut all, mut read) = (Vec::new(), 0);
    for e in &entries {
        let field = |name| e.get(name).and_then(Value::as_str);
        let (Some(id), Some(version), Some(since), Some(until)) = (field("id"), field("version"), field("since"), field("until")) else {
            continue;
        };
        read += 1;
        if since == NO_BUILD
            && until == NO_BUILD
            && !id.is_empty()
            && id.len() <= 200
            && !id.chars().any(char::is_control)
            && JetBrains.is_version(version)
        {
            let why = "JetBrains withdrew this version, so that IDEs do not load it. Its list gives no reason.".to_owned();
            all.push(Warning { package: id.to_owned(), versions: vec![version.to_owned()], malware: false, why });
        }
    }
    // Mostly unreadable means the file changed its form.
    (read * 2 > entries.len()).then_some(all)
}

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
    fn warning_lists(&self) -> &'static [List] {
        &[BROKEN]
    }
    /// The list is no page for people, so this is the one of the plugin.
    fn advisory_page(&self, id: &str) -> String {
        self.page(id.strip_prefix(BROKEN.prefix).unwrap_or(id), "")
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
    fn reads_only_the_withdrawn_versions() {
        let entry = |id: &str, version: &str, since: &str, until: &str| {
            format!(
                r#"{{"id":"{id}","version":"{version}","since":"{since}","until":"{until}","originalSince":"1","originalUntil":"999"}}"#
            )
        };
        let list = [
            entry("Pythonid", "1.0", "200.0", "200.0"),
            entry("org.old", "1.0", "131.0", "201.0"),
            entry("org.one-build", "1.0", "181.1991", "181.1991"),
            entry("org.gone", "2.0 (Beta), x", "200.0", "200.0"),
        ];
        let found = withdrawn(format!("[{}]", list.join(",")).as_bytes()).unwrap();
        let found: Vec<_> = found.iter().map(|w| (w.package.as_str(), w.versions.join(""), w.malware)).collect();
        assert_eq!(found, [("Pythonid", "1.0".to_owned(), false), ("org.gone", "2.0 (Beta), x".to_owned(), false)]);
        for other in [&b""[..], b"{}", br#"[{"plugin":"a"}]"#] {
            assert!(withdrawn(other).is_none(), "{other:?}");
        }
        assert_eq!(JetBrains.advisory_page("JBBR-pythonid"), "https://plugins.jetbrains.com/plugin/index?xmlId=pythonid");
    }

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

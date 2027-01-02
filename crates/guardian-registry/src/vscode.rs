//! Extensions for VS Code from the Visual Studio Marketplace. Editors download them on their own: nothing of them passes
//! through us. What is installed is compared with what is known afterwards.
//!
//! OSV names the ecosystem `VSCode`, and the one of Open VSX by a suffix to it.

use crate::{AddOn, Ecosystem, List, Listing, Registry, Request, Warning, escaped, text, vsix};
use std::cmp::Ordering;

pub struct VsCode;

/// What Microsoft has removed from the Marketplace, and why. Their repository has it under the MIT license.
const REMOVED: List = List {
    key: "removed",
    prefix: "VSMP-",
    url: "https://raw.githubusercontent.com/microsoft/vsmarketplace/main/RemovedPackages.md",
    page: "https://github.com/microsoft/vsmarketplace/blob/main/RemovedPackages.md",
    largest: 4 << 20,
    read: removed,
};

/// The table of removed extensions, with their name, the day and why. Only some were removed as malware.
fn removed(body: &[u8]) -> Option<Vec<Warning>> {
    let text = std::str::from_utf8(body).ok()?;
    let mut rows = text.lines().filter_map(|l| Some(l.trim().strip_prefix('|')?.split('|').map(str::trim)));
    // Without its head this is another file.
    rows.find_map(|mut cells| (cells.next() == Some("Extension Identifier")).then_some(()))?;
    let (mut all, mut odd) = (Vec::new(), 0);
    for mut cells in rows {
        let (id, _day, kind) = (cells.next().unwrap_or_default(), cells.next(), cells.next().unwrap_or_default());
        // The line below the head.
        if !id.is_empty() && id.bytes().all(|b| b == b'-' || b == b':') {
            continue;
        }
        if !vsix::is_id(id) || kind.is_empty() || kind.len() > 60 || kind.chars().any(char::is_control) {
            odd += 1;
            continue;
        }
        let malware = kind.to_ascii_lowercase().contains("malware");
        let why = if malware {
            "Microsoft removed it from the Visual Studio Marketplace as malware.".to_owned()
        } else {
            format!("Microsoft removed it from the Visual Studio Marketplace. Reason given: {kind}.")
        };
        all.push(Warning { package: id.to_owned(), versions: Vec::new(), malware, why });
    }
    // Mostly unreadable means the file changed its form.
    (odd < all.len()).then_some(all)
}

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
    fn galleries(&self) -> &'static [&'static str] {
        &["marketplace.visualstudio.com"]
    }
    fn warning_lists(&self) -> &'static [List] {
        &[REMOVED]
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
    fn reads_the_removed_extensions() {
        let list = b"# History\n\nText | with a bar\n\n| Extension Identifier | Removal Date | Type |\n|---|---|---|\n\
            | pub.plain | 2/26/2025| Malware |\n|pub.tight |1/2/2025|Impersonation\n| pub.both | 1/2/2025 | Spam / Malware |\n\
            | pub.lower | 1/2/2025 | malware |\n| pub.maybe | 1/2/2025 | Potentially malicious |\n| not an id | 1/2/2025 | Malware |\n\n\
            Legend:\n- Malware - harmful.\n";
        let found = (VsCode.warning_lists()[0].read)(list).unwrap();
        let found: Vec<_> = found.iter().map(|w| (w.package.as_str(), w.malware, w.versions.len())).collect();
        let expected =
            [("pub.plain", true, 0), ("pub.tight", false, 0), ("pub.both", true, 0), ("pub.lower", true, 0), ("pub.maybe", false, 0)];
        assert_eq!(found, expected);
        let why = &(VsCode.warning_lists()[0].read)(list).unwrap()[1].why;
        assert!(why.ends_with("Reason given: Impersonation."), "{why}");
        // Another file, an empty table and one whose form changed are not read.
        for other in [&b""[..], b"<html>", b"| Extension Identifier |\n|---|\n", b"| Extension Identifier |\n| a | b | c |\n"] {
            assert!(removed(other).is_none(), "{other:?}");
        }
        assert_eq!(VsCode.advisory_page("VSMP-pub.plain"), REMOVED.page);
        assert_eq!(VsCode.advisory_page("MAL-1"), "https://osv.dev/vulnerability/MAL-1");
    }

    #[test]
    fn knows_the_page_of_an_extension() {
        assert_eq!(VsCode.page("ms-python.python", "1.0.0"), "https://marketplace.visualstudio.com/items?itemName=ms-python.python");
        assert_eq!(VsCode.page("a.b&x=1", ""), "https://marketplace.visualstudio.com/items?itemName=a.b%26x%3D1");
        assert!(!VsCode.passes_through() && VsCode.is_outside("a.b") && VsCode.only_if_used());
        assert_eq!(VsCode.compare("1.10.0", "1.9.0"), Ordering::Greater);
    }
}

//! Swift packages. They come straight from Git servers, not from a registry, so nothing of them passes through us. What
//! is known about them comes from `Package.resolved`, which pins each to a commit and mostly to a version.
//!
//! A package is named by where its repository is, `github.com/apple/swift-nio`, which is also what OSV does.

mod pins;
use crate::{Ecosystem, Listing, Open, Pin, Registry, Request, Stamp, address, text};
use serde::Deserialize;
use std::{cmp::Ordering, path::Path};

pub struct Swift;

/// Real files are a few KB. Anyone can write one.
const LARGEST: usize = 4 << 20;
const PINS: usize = 5000;
const LONGEST: usize = 200;

/// The formats of version 2 and 3 have the pins at the top, the first one below `object`.
#[derive(Deserialize)]
struct File {
    #[serde(default)]
    pins: Vec<Entry>,
    object: Option<Old>,
}

#[derive(Deserialize)]
struct Old {
    pins: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    identity: Option<String>,
    kind: Option<String>,
    location: Option<String>,
    /// Where a package of a registry came from before.
    #[serde(rename = "originalLocation")]
    original: Option<String>,
    #[serde(rename = "repositoryURL")]
    url: Option<String>,
    state: State,
}

#[derive(Deserialize)]
struct State {
    version: Option<String>,
    branch: Option<String>,
    revision: Option<String>,
}

/// Name, version or what stands in for one, and the commit if it is a version.
struct Pinned {
    package: String,
    version: String,
    commit: Option<String>,
}

fn read(body: &[u8]) -> Vec<Pinned> {
    let Some(file) = (body.len() <= LARGEST).then(|| serde_json::from_slice::<File>(body).ok()).flatten() else { return Vec::new() };
    let pins = file.object.map_or(file.pins, |old| old.pins);
    pins.into_iter().take(PINS).filter_map(pinned).collect()
}

fn pinned(entry: Entry) -> Option<Pinned> {
    let package = match entry.kind.as_deref() {
        // A folder on this Mac.
        Some("localSourceControl" | "fileSystem") => return None,
        Some("registry") => entry.original.as_deref().and_then(repository).or_else(|| entry.identity.as_deref().and_then(identity))?,
        _ => repository(entry.location.as_deref().or(entry.url.as_deref())?)?,
    };
    let commit = entry.state.revision.filter(|r| is_commit(r)).map(|r| r.to_ascii_lowercase());
    if let Some(version) = entry.state.version.filter(|v| Swift.is_version(v)) {
        return Some(Pinned { package, version, commit });
    }
    // A branch or a single commit, which must not look like a version.
    let short = commit.as_deref().map(|c| &c[..7]);
    let branch = entry.state.branch.filter(|b| !b.is_empty() && b.len() <= LONGEST / 2 && !b.chars().any(char::is_control));
    let version = match (branch, short) {
        (Some(branch), Some(short)) => format!("branch {branch} @ {short}"),
        (Some(branch), None) => format!("branch {branch}"),
        (None, short) => format!("commit {}", short?),
    };
    Some(Pinned { package, version, commit: None })
}

fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The name that a package of a registry has: `scope.name`.
fn identity(text: &str) -> Option<String> {
    let plain = !text.is_empty() && text.len() <= LONGEST && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    plain.then(|| text.to_ascii_lowercase())
}

fn is_host(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// `host/path` of a Git address, without what only tells how to reach it. Lower case, since the large servers do not
/// tell names apart by case. `None` for a folder.
fn repository(url: &str) -> Option<String> {
    let url = url.trim();
    let (server, path) = match url.split_once("://") {
        Some((scheme, rest)) => {
            matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http" | "ssh" | "git" | "git+ssh").then_some(())?;
            rest.split_once('/')?
        }
        // The short form of SSH: `git@github.com:apple/swift-nio.git`.
        None => url.split_once(':').filter(|(server, _)| !server.contains('/'))?,
    };
    let server = server.rsplit('@').next()?;
    let (host, port) = server.split_once(':').unwrap_or((server, ""));
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let port = match port {
        // The usual ones are only other ways to the same repository.
        "" | "22" | "80" | "443" | "9418" => String::new(),
        p => format!(":{}", p.parse::<u16>().ok()?),
    };
    let path = bare(path.split(['?', '#']).next()?);
    let plain = !path.is_empty()
        && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~+%@/".contains(&b))
        && !path.split('/').any(|p| p.is_empty() || p == "." || p == "..");
    let name = format!("{host}{port}/{path}");
    (is_host(&host) && plain && name.len() <= LONGEST).then_some(name)
}

fn bare(path: &str) -> String {
    path.trim().to_ascii_lowercase().trim_matches('/').trim_end_matches(".git").trim_end_matches('/').to_owned()
}

impl Ecosystem for Swift {
    fn id(&self) -> &'static str {
        "swift"
    }
    fn name(&self) -> &'static str {
        "Swift"
    }
    fn osv(&self) -> &'static str {
        "SwiftURL"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["Package.swift"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }
    fn classify(&self, _host: &str, _path: &str) -> Request {
        Request::Other
    }
    fn normalize(&self, package: &str) -> String {
        let address = package.contains("://") || (package.contains('@') && package.contains(':'));
        address.then(|| repository(package)).flatten().unwrap_or_else(|| bare(package))
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        text::semver(a, b)
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 64 && semver::Version::parse(version).is_ok()
    }

    fn page(&self, package: &str, _version: &str) -> String {
        let server = |host: &str| host.split_once(':').map_or(is_host(host), |(h, p)| is_host(h) && p.parse::<u16>().is_ok());
        match package.split_once('/').filter(|(host, _)| server(host)) {
            Some((host, path)) => address(&format!("https://{host}"), &[path]),
            // Only a registry knows where such a package is.
            None => "https://www.swift.org/packages/".into(),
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

    fn lockfiles(&self) -> &'static [&'static str] {
        &["Package.resolved"]
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        read(body).into_iter().map(|p| Pin { package: p.package, version: p.version }).collect()
    }
    fn stamps(&self, _file: &str, body: &[u8]) -> Vec<Stamp> {
        read(body).into_iter().filter_map(|p| Some(Stamp { package: p.package, version: p.version, stands_for: p.commit? })).collect()
    }
    fn changes_page(&self, package: &str, from: &str, to: &str) -> Option<String> {
        // Only where the form of such a page is certain.
        let path = package.strip_prefix("github.com/").filter(|p| p.split('/').count() == 2)?;
        (is_commit(from) && is_commit(to)).then(|| address("https://github.com", &[path, "compare", &format!("{from}...{to}")]))
    }

    /// Xcode keeps the file deep inside a project or workspace, which is not the project itself.
    fn project_folder<'a>(&self, folder: &'a Path) -> &'a Path {
        if !folder.ends_with("xcshareddata/swiftpm") {
            return folder;
        }
        let xcode = |f: &Path| f.extension().is_some_and(|e| e == "xcodeproj" || e == "xcworkspace");
        folder.ancestors().skip(2).find(|f| !xcode(f)).unwrap_or(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "f455c2975872ccd2d9c81594c658af65716e9b9a";

    fn pins(body: &str) -> Vec<(String, String)> {
        Swift.locked("Package.resolved", body.as_bytes()).into_iter().map(|p| (p.package, p.version)).collect()
    }

    fn pair(package: &str, version: &str) -> (String, String) {
        (package.into(), version.into())
    }

    #[test]
    fn one_repository_has_one_name() {
        for url in [
            "https://github.com/Apple/Swift-NIO.git",
            "https://github.com/apple/swift-nio",
            "http://GitHub.com/apple/swift-nio/",
            "https://token@github.com:443/apple/swift-nio.git",
            "ssh://git@github.com/apple/swift-nio.git",
            "ssh://git@github.com:22/apple/swift-nio",
            "git://github.com/apple/swift-nio.git",
            "git@github.com:apple/swift-nio.git",
        ] {
            assert_eq!(repository(url).as_deref(), Some("github.com/apple/swift-nio"), "{url}");
            assert_eq!(Swift.normalize(url), "github.com/apple/swift-nio", "{url}");
        }
        assert_eq!(Swift.normalize("github.com/emqx/CocoaMQTT"), "github.com/emqx/cocoamqtt", "as OSV writes it");
        for name in ["github.com/a/b", "git.example.com:8443/a/b", "scope.name"] {
            assert_eq!(Swift.normalize(&Swift.normalize(name)), name);
        }
        assert_ne!(repository("https://mirror.example.com/apple/swift-nio"), repository("https://github.com/apple/swift-nio"));
        for odd in [
            "",
            "/Users/me/lib",
            "../lib",
            "file:///Users/me/lib",
            "https://github.com",
            "https://github.com/",
            "https://a b/c",
            "https://h/a/../b",
            "https://h:x/a",
            "https://h/a b",
        ] {
            assert_eq!(repository(odd), None, "{odd}");
        }
    }

    #[test]
    fn reads_every_format() {
        let one = format!(
            r#"{{"object":{{"pins":[{{"package":"A","repositoryURL":"https://github.com/x/a.git","state":{{"branch":null,"revision":"{A}","version":"1.2.3"}}}}]}},"version":1}}"#
        );
        let two = format!(
            r#"{{"pins":[{{"identity":"a","kind":"remoteSourceControl","location":"https://github.com/x/a","state":{{"revision":"{A}","version":"1.2.3"}}}}],"version":2}}"#
        );
        let three = two.replace(r#""version":2"#, r#""version":3,"originHash":"ab""#);
        for body in [one, two, three] {
            assert_eq!(pins(&body), [pair("github.com/x/a", "1.2.3")], "{body}");
            let stamps = Swift.stamps("Package.resolved", body.as_bytes());
            assert_eq!(stamps, [Stamp { package: "github.com/x/a".into(), version: "1.2.3".into(), stands_for: A.into() }]);
        }
    }

    #[test]
    fn what_is_no_version_does_not_look_like_one() {
        let pin = |state: &str| {
            format!(
                r#"{{"pins":[{{"identity":"a","kind":"remoteSourceControl","location":"https://github.com/x/a","state":{state}}}],"version":2}}"#
            )
        };
        for (state, shown) in [
            (format!(r#"{{"branch":"main","revision":"{A}"}}"#), "branch main @ f455c29"),
            (format!(r#"{{"revision":"{A}"}}"#), "commit f455c29"),
            (format!(r#"{{"version":"main please","revision":"{A}"}}"#), "commit f455c29"),
            (r#"{"branch":"main","revision":"zz"}"#.into(), "branch main"),
        ] {
            let body = pin(&state);
            assert_eq!(pins(&body), [pair("github.com/x/a", shown)], "{state}");
            assert!(!Swift.is_version(shown));
            assert!(Swift.stamps("Package.resolved", body.as_bytes()).is_empty(), "nothing to move: {state}");
        }
        assert!(pins(&pin("{}")).is_empty());
    }

    #[test]
    fn leaves_out_folders_and_bounds_what_it_reads() {
        let body = r#"{"pins":[
            {"identity":"a","kind":"localSourceControl","location":"/Users/me/a","state":{"version":"1.0.0"}},
            {"identity":"Scope.Name","kind":"registry","location":"","state":{"version":"2.0.0"}},
            {"identity":"scope.b","kind":"registry","location":"","originalLocation":"https://github.com/x/b","state":{"version":"2.0.0"}},
            {"identity":"c","kind":"remoteSourceControl","location":"file:///tmp/c","state":{"version":"1.0.0"}}],"version":3}"#;
        assert_eq!(pins(body), [pair("scope.name", "2.0.0"), pair("github.com/x/b", "2.0.0")]);
        let long = format!(r#"{{"pins":[{{"location":"https://github.com/x/{}","state":{{"version":"1.0.0"}}}}]}}"#, "a".repeat(LONGEST));
        assert!(pins(&long).is_empty());
        assert!(pins(&format!("{}{}", pins_of(1), " ".repeat(LARGEST))).is_empty());
        assert_eq!(pins(&pins_of(PINS + 1)).len(), PINS);
    }

    fn pins_of(n: usize) -> String {
        let pin = r#"{"location":"https://h/a","state":{"version":"1.0.0"}}"#;
        format!(r#"{{"pins":[{}]}}"#, vec![pin; n].join(","))
    }

    #[test]
    fn knows_pages_and_project_folders() {
        let b = "a".repeat(40);
        assert_eq!(Swift.changes_page("github.com/x/a", A, &b), Some(format!("https://github.com/x/a/compare/{A}...{b}")));
        assert_eq!(Swift.changes_page("gitlab.com/x/a", A, &b), None);
        assert_eq!(Swift.changes_page("github.com/x/a", A, "main"), None);
        assert_eq!(Swift.page("github.com/x/a", "1.0.0"), "https://github.com/x/a");
        assert_eq!(Swift.page("evil host/x", ""), "https://www.swift.org/packages/");
        for (from, project) in [
            ("/p/App.xcodeproj/project.xcworkspace/xcshareddata/swiftpm", "/p"),
            ("/p/App.xcworkspace/xcshareddata/swiftpm", "/p"),
            ("/p/lib", "/p/lib"),
        ] {
            assert_eq!(Swift.project_folder(Path::new(from)), Path::new(project), "{from}");
        }
    }
}

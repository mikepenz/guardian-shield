//! Maven repositories, used by Gradle and Maven.

use crate::{Algorithm, Dates, Ecosystem, Listing, Registry, Release, Request, text};
use std::{cmp::Ordering, collections::HashSet};

pub struct Maven;

/// Where the repository starts on each host.
fn base(host: &str) -> &'static str {
    match host {
        "dl.google.com" => "/dl/android/maven2/",
        "plugins.gradle.org" => "/m2/",
        _ => "/maven2/",
    }
}

const PACKAGES: [&str; 7] = [".jar", ".aar", ".pom", ".module", ".war", ".klib", ".zip"];

impl Ecosystem for Maven {
    fn id(&self) -> &'static str { "maven" }
    fn name(&self) -> &'static str { "Gradle" }
    fn osv(&self) -> &'static str { "Maven" }
    fn hosts(&self) -> &'static [&'static str] { &["repo.maven.apache.org", "repo1.maven.org", "dl.google.com", "plugins.gradle.org"] }
    fn page(&self, package: &str, version: &str) -> String {
        let (group, name) = package.split_once(':').unwrap_or((package, ""));
        if name.ends_with(".gradle.plugin") {
            return crate::address("https://plugins.gradle.org/plugin", &[group, version]);
        }
        // Google's website finds packages by the part after the hash.
        if ["androidx.", "com.android.", "com.google.android.", "com.google.firebase"].iter().any(|g| group.starts_with(g)) {
            return format!("https://maven.google.com/web/index.html#{}", &crate::address("", &[&[group, name, version].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(":")])[1..]);
        }
        crate::address("https://central.sonatype.com/artifact", &[group, name, version])
    }
    fn manifests(&self) -> &'static [&'static str] { &["settings.gradle.kts", "settings.gradle", "build.gradle.kts", "build.gradle", "pom.xml"] }
    fn compare(&self, a: &str, b: &str) -> Ordering { compare(a, b) }
    fn is_preview(&self, version: &str) -> bool {
        // `33.5.0-jre` and `1.0.Final` are normal releases.
        let v = version.to_ascii_lowercase();
        ["alpha", "beta", "-rc", ".rc", ".cr", "-cr", "snapshot", "-m", ".m", "preview", "eap", "dev"].iter().any(|w| {
            v.match_indices(w).any(|(i, _)| w.len() > 2 && !w.starts_with(['-', '.']) || v[i + w.len()..].starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) || v.len() == i + w.len())
        })
    }
    fn publisher(&self, package: &str) -> String { package.split_once(':').map_or_else(|| package.into(), |(group, _)| format!("{group}:*")) }

    fn classify(&self, host: &str, path: &str) -> Request {
        // dl.google.com also serves Chrome, Android Studio and more.
        let Some(path) = path.strip_prefix(base(host)) else { return Request::Other };
        let parts: Vec<&str> = path.split('/').collect();
        let file = parts[parts.len() - 1];
        if let Some(checksum) = file.strip_prefix("maven-metadata.xml") {
            let checksum = match checksum {
                "" => None,
                ".md5" => Some(Algorithm::Md5),
                ".sha1" => Some(Algorithm::Sha1),
                ".sha256" => Some(Algorithm::Sha256),
                ".sha512" => Some(Algorithm::Sha512),
                _ => return Request::Other,
            };
            return match &parts[..parts.len() - 1] {
                [.., last] if last.ends_with("-SNAPSHOT") => Request::Other,
                [group @ .., artifact] if !group.is_empty() => Request::Listing { package: format!("{}:{artifact}", group.join(".")), checksum },
                _ => Request::Other,
            };
        }
        match &parts[..] {
            [group @ .., artifact, version, file] if !group.is_empty() && file.strip_prefix(artifact).is_some_and(|f| f.starts_with('-')) => {
                Request::Artifact { package: format!("{}:{artifact}", group.join(".")), version: (*version).into(), file: (*file).into() }
            }
            _ if PACKAGES.iter().any(|p| file.ends_with(p)) => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    fn registries(&self) -> &'static [Registry] {
        &[
            Registry { name: "Maven Central", hosts: &["repo.maven.apache.org", "repo1.maven.org"] },
            Registry { name: "Google", hosts: &["dl.google.com"] },
            Registry { name: "Gradle plugins", hosts: &["plugins.gradle.org"] },
        ]
    }
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> { path.strip_prefix(base(host)).map(str::to_owned) }

    fn is_package(&self, file: &str) -> bool { PACKAGES.iter().any(|p| file.ends_with(p)) && !file.ends_with(".pom") && !file.ends_with(".module") }
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> { None }
    fn dates(&self) -> Dates { Dates::Probe }
    fn probe_path(&self, path: &str, package: &str, version: &str) -> Option<String> {
        let (group, artifact) = package.split_once(':')?;
        let base = ["/dl/android/maven2/", "/m2/", "/maven2/"].into_iter().find(|b| path.starts_with(b))?;
        // Versions come from a document, so make sure they stay one part of the path.
        let safe = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)) && !s.contains("..");
        (safe(group) && safe(artifact) && safe(version)).then(|| format!("{base}{}/{artifact}/{version}/{artifact}-{version}.pom", group.replace('.', "/")))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let xml = std::str::from_utf8(body).ok()?;
        let releases = spans(xml).map(|(_, version, _)| Release { version: version.to_owned(), file: None, published: None }).collect();
        Some(Listing { last_change: tag(xml, "lastUpdated").and_then(|(_, v)| text::compact_date(v)), releases })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let xml = std::str::from_utf8(body).ok()?;
        let (mut out, mut from, mut gone, mut left) = (String::with_capacity(xml.len()), 0, HashSet::new(), Vec::new());
        for ((start, version, end), hidden) in spans(xml).zip(hidden) {
            if *hidden {
                out.push_str(&xml[from..start]);
                from = end;
                gone.insert(version);
            } else {
                left.push(version);
            }
        }
        out.push_str(&xml[from..]);
        let newest = |stable: bool| left.iter().filter(|v| !stable || is_stable(v)).max_by(|a, b| compare(a, b)).copied();
        for name in ["latest", "release"] {
            if let Some((at, value)) = tag(&out, name).map(|(i, v)| (i, v.to_owned())).filter(|(_, v)| gone.contains(v.as_str())) {
                out.replace_range(at..at + value.len(), newest(true).or_else(|| newest(false)).unwrap_or_default());
            }
        }
        Some(out.into_bytes())
    }
}

/// Position and text of the first `<name>` element.
fn tag<'a>(xml: &'a str, name: &str) -> Option<(usize, &'a str)> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    Some((start, &xml[start..start + xml[start..].find('<')?]))
}

/// Start, text and end of every `<version>` in the list, each including the white space before it.
fn spans(xml: &str) -> impl Iterator<Item = (usize, &str, usize)> {
    let list = xml.find("<versions>").map_or(xml.len(), |i| i + "<versions>".len());
    let end = xml[list..].find("</versions>").map_or(list, |i| list + i);
    let mut at = list;
    std::iter::from_fn(move || {
        let open = at + xml[at..end].find("<version>")?;
        let text = open + "<version>".len();
        let close = text + xml[text..end].find("</version>")?;
        let start = at + xml[at..open].trim_end().len();
        at = close + "</version>".len();
        Some((start, &xml[text..close], at))
    })
}

fn is_stable(v: &str) -> bool {
    let v = v.to_ascii_lowercase();
    !["alpha", "beta", "rc", "snapshot", "dev", "milestone", "preview", "eap", "-m"].iter().any(|q| v.contains(q))
}

/// Maven's order: numbers count as numbers, and known words rank around the release.
fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (tokens(a), tokens(b));
    for i in 0..a.len().max(b.len()) {
        let o = match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => a.cmp(b),
            (Some(a), None) => a.cmp(&Token::RELEASE),
            (None, Some(b)) => Token::RELEASE.cmp(b),
            (None, None) => Ordering::Equal,
        };
        if o.is_ne() {
            return o;
        }
    }
    Ordering::Equal
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Token {
    /// alpha 0, beta 1, milestone 2, rc 3, snapshot 4, release 5, sp 6
    Word(u8),
    Other(String),
    Number(u128),
}

impl Token {
    const RELEASE: Self = Self::Word(5);
}

fn tokens(v: &str) -> Vec<Token> {
    let v = v.to_ascii_lowercase();
    let (mut out, b, mut i) = (Vec::new(), v.as_bytes(), 0);
    while i < b.len() {
        let digit = b[i].is_ascii_digit();
        if !digit && matches!(b[i], b'.' | b'-' | b'_' | b'+') {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() == digit && !matches!(b[i], b'.' | b'-' | b'_' | b'+') {
            i += 1;
        }
        let part = &v[start..i];
        out.push(if digit {
            match part.parse() {
                // `1.0` equals `1`.
                Ok(0) => Token::RELEASE,
                n => Token::Number(n.unwrap_or(u128::MAX)),
            }
        } else {
            match part {
                "alpha" | "a" => Token::Word(0),
                "beta" | "b" => Token::Word(1),
                "milestone" | "m" => Token::Word(2),
                "rc" | "cr" => Token::Word(3),
                "snapshot" => Token::Word(4),
                "ga" | "final" | "release" => Token::RELEASE,
                "sp" => Token::Word(6),
                other => Token::Other(other.to_owned()),
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "<metadata>\n  <versioning>\n    <latest>2.0</latest>\n    <release>2.0</release>\n    <versions>\n      <version>1.0</version>\n      <version>1.1-rc1</version>\n      <version>2.0</version>\n    </versions>\n    <lastUpdated>20241106223710</lastUpdated>\n  </versioning>\n</metadata>\n";

    #[test]
    fn previews_are_told_from_releases() {
        for v in ["1.0.0-alpha01", "2.0-rc-1", "2.0-RC1", "3.0-M2", "1.0-SNAPSHOT", "2.4.0-Beta2", "7.0.0.CR1", "9.5.0-dev-123"] {
            assert!(Maven.is_preview(v), "{v}");
        }
        for v in ["33.5.0-jre", "1.0.0.Final", "1.12.1", "42.7.8", "2.0.0-mercury", "5.4.0.RELEASE"] {
            assert!(!Maven.is_preview(v), "{v}");
        }
        assert_eq!(Maven.publisher("androidx.core:core"), "androidx.core:*");
    }

    #[test]
    fn requests() {
        let c = |h, p| crate::classify(&Maven, h, p);
        let core = "/dl/android/maven2/androidx/core/core/1.13.0/core-1.13.0.aar";
        assert_eq!(c("dl.google.com", core), Request::Artifact { package: "androidx.core:core".into(), version: "1.13.0".into(), file: "core-1.13.0.aar".into() });
        assert_eq!(c("dl.google.com", "/chrome/mac/googlechrome.dmg"), Request::Other);
        assert_eq!(c("repo1.maven.org", "/maven2/org/slf4j/slf4j-api/maven-metadata.xml.sha1"), Request::Listing { package: "org.slf4j:slf4j-api".into(), checksum: Some(Algorithm::Sha1) });
        assert_eq!(c("repo1.maven.org", "/maven2/a/b/1-SNAPSHOT/maven-metadata.xml"), Request::Other);
        assert_eq!(c("repo1.maven.org", "/maven2/evil.jar"), Request::Unrecognized);
        assert_eq!(Maven.probe_path("/m2/a/b/maven-metadata.xml", "a.x:b", "1").unwrap(), "/m2/a/x/b/1/b-1.pom");
        assert_eq!(Maven.probe_path("/m2/x", "a:b", "../1"), None);
    }

    #[test]
    fn hides_versions_and_moves_latest_back() {
        let l = Maven.parse(DOC.as_bytes()).unwrap();
        assert_eq!(l.last_change, Some(1_730_932_630));
        assert_eq!(l.releases.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["1.0", "1.1-rc1", "2.0"]);
        let out = String::from_utf8(Maven.hide(DOC.as_bytes(), &[false, false, true]).unwrap()).unwrap();
        assert_eq!(out, DOC.replace("\n      <version>2.0</version>", "").replace(">2.0<", ">1.0<"));
        assert_eq!(Maven.hide(DOC.as_bytes(), &[false; 3]).unwrap(), DOC.as_bytes());
    }

    #[test]
    fn maven_version_order() {
        let sorted = ["1.0-alpha1", "1.0-alpha2", "1.0-beta1", "1.0-m1", "1.0-rc1", "1.0-SNAPSHOT", "1.0", "1.0-sp1", "1.0.1", "1.2", "1.10", "2.0"];
        for w in sorted.windows(2) {
            assert_eq!(compare(w[0], w[1]), Ordering::Less, "{} < {}", w[0], w[1]);
        }
        assert_eq!(compare("1.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare("1.0.final", "1"), Ordering::Equal);
    }
}

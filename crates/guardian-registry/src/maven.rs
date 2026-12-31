//! Maven repositories, used by Gradle and Maven.

mod repositories;

mod pins;
use crate::{Address, Algorithm, Cache, Dates, Ecosystem, Listing, Open, Pin, Read, Registry, Release, Request, text};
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

const GRADLE: Cache = Cache { folder: ".gradle/caches/modules-2/files-2.1", depth: 4, read: Read::Nothing };
/// Read, to tell downloads from what was published on this Mac.
const M2: Cache = Cache { folder: ".m2/repository", depth: 16, read: Read::Named("_remote.repositories") };

impl Ecosystem for Maven {
    fn id(&self) -> &'static str {
        "maven"
    }
    fn name(&self) -> &'static str {
        "Gradle"
    }
    fn shown_at_first(&self) -> bool {
        true
    }
    fn osv(&self) -> &'static str {
        "Maven"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["repo.maven.apache.org", "repo1.maven.org", "dl.google.com", "plugins.gradle.org"]
    }
    fn root(&self) -> (&'static str, &'static str) {
        ("repo1.maven.org", "/maven2/")
    }
    /// Google serves the same repository twice.
    fn usual_path(&self, host: &str, path: &str) -> Option<String> {
        (host == "dl.google.com").then(|| path.strip_prefix("/android/maven2/"))?.map(|p| format!("{}{p}", base(host)))
    }
    fn page(&self, package: &str, version: &str) -> String {
        let (group, name) = package.split_once(':').unwrap_or((package, ""));
        if name.ends_with(".gradle.plugin") {
            return crate::address("https://plugins.gradle.org/plugin", &[group, version]);
        }
        // Google's website finds packages by the part after the hash.
        if ["androidx.", "com.android.", "com.google.android.", "com.google.firebase"].iter().any(|g| group.starts_with(g)) {
            return format!(
                "https://maven.google.com/web/index.html#{}",
                &crate::address("", &[&[group, name, version].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(":")])[1..]
            );
        }
        crate::address("https://central.sonatype.com/artifact", &[group, name, version])
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["settings.gradle.kts", "settings.gradle", "build.gradle.kts", "build.gradle", "pom.xml"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(path, text)
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        compare(a, b)
    }
    fn is_preview(&self, version: &str) -> bool {
        // `33.5.0-jre` and `1.0.Final` are normal releases.
        let v = version.to_ascii_lowercase();
        ["alpha", "beta", "-rc", ".rc", ".cr", "-cr", "snapshot", "-m", ".m", "preview", "eap", "dev"].iter().any(|w| {
            v.match_indices(w).any(|(i, _)| {
                w.len() > 2 && !w.starts_with(['-', '.'])
                    || v[i + w.len()..].starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.'))
                    || v.len() == i + w.len()
            })
        })
    }
    fn publisher(&self, package: &str) -> String {
        package.split_once(':').map_or_else(|| package.into(), |(group, _)| format!("{group}:*"))
    }

    fn classify(&self, host: &str, path: &str) -> Request {
        // dl.google.com also serves Chrome, Android Studio and more.
        let Some(path) = path.strip_prefix(base(host)) else {
            // Google's second address was turned into the first before. If it still shows up, it was written in an odd way.
            return if self.usual_path(host, path).is_some() { Request::Unrecognized } else { Request::Other };
        };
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
                [group @ .., artifact] if !group.is_empty() => {
                    Request::Listing { package: format!("{}:{artifact}", group.join(".")), checksum }
                }
                _ => Request::Other,
            };
        }
        match &parts[..] {
            [group @ .., artifact, version, file]
                if !group.is_empty() && file.strip_prefix(artifact).is_some_and(|f| f.starts_with('-')) =>
            {
                Request::Artifact { package: format!("{}:{artifact}", group.join(".")), version: (*version).into(), file: (*file).into() }
            }
            _ if PACKAGES.iter().any(|p| file.ends_with(p)) => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    // The whole path of the host stays below the start, so that the repository has its usual place in it:
    // `<server>/_maven/maven2/`. Every host has its own start, since all four keep the repository in another place.
    fn mounts(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("_maven", "repo.maven.apache.org"),
            ("_repo1", "repo1.maven.org"),
            ("_google", "dl.google.com"),
            ("_gradle-plugins", "plugins.gradle.org"),
        ]
    }
    fn offers(&self, host: &str, path: &str) -> bool {
        let file = path.split(['?', '#']).next().unwrap_or_default();
        // Google's host and the portal's serve downloads and websites as well, and a path can be written to leave the part.
        (path.starts_with(base(host)) || self.usual_path(host, path).is_some()) && crate::plain(file).is_some()
    }
    fn closes_only(&self, host: &str) -> Option<&'static str> {
        // Chrome and Android Studio come from Google's host, and the plugin portal is a website. Java programs fetch the libraries.
        matches!(host, "dl.google.com" | "plugins.gradle.org").then_some("/bin/java")
    }

    fn registries(&self) -> &'static [Registry] {
        &[
            Registry { name: "Maven Central", hosts: &["repo.maven.apache.org", "repo1.maven.org"] },
            Registry { name: "Google Maven", hosts: &["dl.google.com"] },
            Registry { name: "Gradle plugins", hosts: &["plugins.gradle.org"] },
        ]
    }
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        path.strip_prefix(base(host)).map(str::to_owned)
    }

    fn signed_by(&self) -> Option<&'static str> {
        Some(
            "Publishers sign with their own key, which has to stay the same. Most of Maven Central has it. Many Gradle plugins and some of Google’s libraries don’t.",
        )
    }
    fn signature_path(&self, path: &str) -> Option<String> {
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let side = [".asc", ".md5", ".sha1", ".sha256", ".sha512", ".sigstore", ".sigstore.json"].iter().any(|s| path.ends_with(s));
        (!side).then(|| format!("{path}.asc"))
    }

    fn is_package(&self, file: &str) -> bool {
        PACKAGES.iter().any(|p| file.ends_with(p)) && !file.ends_with(".pom") && !file.ends_with(".module")
    }
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    fn probe_path(&self, path: &str, package: &str, version: &str) -> Option<String> {
        let (group, artifact) = package.split_once(':')?;
        let base = ["/dl/android/maven2/", "/m2/", "/maven2/"].into_iter().find(|b| path.starts_with(b))?;
        // Versions come from a document, so make sure they stay one part of the path.
        (safe(group) && safe(artifact) && safe(version))
            .then(|| format!("{base}{}/{artifact}/{version}/{artifact}-{version}.pom", group.replace('.', "/")))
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

    fn is_settings(&self, file: &str) -> bool {
        repositories::is_settings(file)
    }
    fn hidden_settings(&self) -> &'static [&'static str] {
        repositories::HIDDEN
    }
    fn home_settings(&self) -> &'static [&'static str] {
        repositories::HOME
    }
    fn repositories(&self, file: &str, body: &[u8]) -> Vec<Address> {
        repositories::repositories(file, body)
    }
    fn forwarders(&self) -> &'static [&'static str] {
        &["maven.google.com"]
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        &["gradle.lockfile", "buildscript-gradle.lockfile", "verification-metadata.xml"]
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        let text = std::str::from_utf8(body).unwrap_or_default();
        let mut pins: Vec<Pin> = if file == "verification-metadata.xml" {
            components(text).filter_map(|[group, name, version]| pin(group, name, version)).collect()
        } else {
            // `group:artifact:version=configurations`. Comments and `empty=` are not three parts.
            let coordinate = |line: &str| {
                let mut parts = line.split_once('=')?.0.split(':');
                match (parts.next(), parts.next(), parts.next(), parts.next()) {
                    (Some(group), Some(artifact), Some(version), None) => pin(group, artifact, version),
                    _ => None,
                }
            };
            text.lines().filter_map(coordinate).collect()
        };
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    // A version counts when a package file of it was downloaded. Descriptions are also fetched for versions that are never
    // used, so a version with only a .pom or .module is left out, and with it BOMs and parents, which hold no code.
    fn caches(&self) -> &'static [Cache] {
        &[GRADLE, M2]
    }
    fn cached(&self, cache: &Cache, path: &str, body: &[u8]) -> Option<Pin> {
        let is_code = |file: &str| self.is_package(file) && !file.ends_with("-sources.jar") && !file.ends_with("-javadoc.jar");
        if *cache == M2 {
            // Maven notes next to each download where it came from. Publishing on this Mac names no repository,
            // or leaves no note at all.
            let mut parts = path.rsplitn(4, '/');
            let ("_remote.repositories", version, artifact, group) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?) else {
                return None;
            };
            let downloaded = |line: &str| {
                line.trim_end()
                    .strip_suffix('=')
                    .and_then(|l| l.split_once('>'))
                    .is_some_and(|(file, from)| !from.is_empty() && is_code(file))
            };
            std::str::from_utf8(body).ok()?.lines().any(downloaded).then(|| pin(&group.replace('/', "."), artifact, version))?
        } else {
            let mut parts = path.split('/');
            match (parts.next(), parts.next(), parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(group), Some(artifact), Some(version), Some(_hash), Some(file), None) if is_code(file) => {
                    pin(group, artifact, version)
                }
                _ => None,
            }
        }
    }
}

/// Whether text from outside is fine as one part of a coordinate or a path.
fn safe(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)) && !s.contains("..")
}

/// `None` for SNAPSHOTs, which change in place, and for what is not a plain coordinate.
fn pin(group: &str, artifact: &str, version: &str) -> Option<Pin> {
    let plain = [group, artifact, version].into_iter().all(safe) && !version.ends_with("-SNAPSHOT");
    plain.then(|| Pin { package: Maven.normalize(&format!("{group}:{artifact}")), version: version.to_owned() })
}

/// Group, name and version of every `<component>` in Gradle's verification file.
fn components(xml: &str) -> impl Iterator<Item = [&str; 3]> {
    xml.split("<component").skip(1).filter_map(|rest| {
        // Not `<components>`.
        let tag = rest.split_once('>')?.0.strip_prefix(char::is_whitespace)?;
        let mut found = [""; 3];
        // Every other piece between quotes is a value, and the one before it ends with the name.
        let mut pieces = tag.split('"');
        while let (Some(key), Some(value)) = (pieces.next(), pieces.next()) {
            if let Some(i) = ["group=", "name=", "version="].iter().position(|k| key.trim() == *k) {
                found[i] = value;
            }
        }
        Some(found)
    })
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
    fn our_own_server_hands_out_only_what_is_a_repository() {
        for (host, path, yes) in [
            ("repo.maven.apache.org", "/maven2/org/slf4j/slf4j-api/maven-metadata.xml", true),
            ("repo1.maven.org", "/maven2/", true),
            ("plugins.gradle.org", "/m2/org/x/x/1/x-1.pom", true),
            ("dl.google.com", "/dl/android/maven2/androidx/core/core/1.13.0/core-1.13.0.aar", true),
            ("dl.google.com", "/android/maven2/androidx/core/core/1.13.0/core-1.13.0.aar", true),
            ("dl.google.com", "/chrome/mac/googlechrome.dmg", false),
            ("dl.google.com", "/dl/android/maven2/../studio/a.zip", false),
            ("plugins.gradle.org", "/api/gradle/9.0/plugin/use/x/1", false),
            ("repo.maven.apache.org", "/index.html", false),
            ("repo.maven.apache.org", "/maven2/%2e%2e/x", false),
        ] {
            assert_eq!(Maven.offers(host, path), yes, "{host}{path}");
        }
        assert_eq!((Maven.closes_only("dl.google.com"), Maven.closes_only("plugins.gradle.org")), (Some("/bin/java"), Some("/bin/java")));
        assert_eq!(Maven.closes_only("repo.maven.apache.org"), None, "Central serves nothing else");
        let hosts = Maven.hosts();
        assert!(Maven.mounts().iter().all(|(start, host)| hosts.contains(host) && start.starts_with('_')));
        assert_eq!(Maven.mounts().len(), hosts.len(), "every host has its place");
    }

    #[test]
    fn requests() {
        let c = |h, p| crate::classify(&Maven, h, p);
        let core = "/dl/android/maven2/androidx/core/core/1.13.0/core-1.13.0.aar";
        assert_eq!(
            c("dl.google.com", core),
            Request::Artifact { package: "androidx.core:core".into(), version: "1.13.0".into(), file: "core-1.13.0.aar".into() }
        );
        assert_eq!(c("dl.google.com", "/chrome/mac/googlechrome.dmg"), Request::Other);
        assert_eq!(Maven.usual_path("dl.google.com", &core[3..]).as_deref(), Some(core), "Google has a second address for the same files");
        assert_eq!((Maven.usual_path("dl.google.com", core), Maven.usual_path("repo1.maven.org", &core[3..])), (None, None));
        assert_eq!(
            c("repo1.maven.org", "/maven2/org/slf4j/slf4j-api/maven-metadata.xml.sha1"),
            Request::Listing { package: "org.slf4j:slf4j-api".into(), checksum: Some(Algorithm::Sha1) }
        );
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
        let sorted =
            ["1.0-alpha1", "1.0-alpha2", "1.0-beta1", "1.0-m1", "1.0-rc1", "1.0-SNAPSHOT", "1.0", "1.0-sp1", "1.0.1", "1.2", "1.10", "2.0"];
        for w in sorted.windows(2) {
            assert_eq!(compare(w[0], w[1]), Ordering::Less, "{} < {}", w[0], w[1]);
        }
        assert_eq!(compare("1.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare("1.0.final", "1"), Ordering::Equal);
    }

    fn found(package: &str, version: &str) -> Pin {
        Pin { package: package.into(), version: version.into() }
    }

    #[test]
    fn gradle_lockfiles() {
        let body = b"# Comment: a:b=c\r\norg.example:zeta:2.0=runtimeClasspath\r\norg.example:alpha:1.0-jre=compileClasspath,runtimeClasspath\norg.example:zeta:2.0=testRuntimeClasspath\norg.example:moving:1.0-SNAPSHOT=runtimeClasspath\norg.example:short=x\nno.equals:a:1\nempty=annotationProcessor\n";
        for file in ["gradle.lockfile", "buildscript-gradle.lockfile"] {
            assert_eq!(Maven.locked(file, body), [found("org.example:alpha", "1.0-jre"), found("org.example:zeta", "2.0")]);
        }
    }

    #[test]
    fn verification_metadata() {
        let body = br#"<verification-metadata>
   <configuration>
      <trusted-artifacts><trust group="org.trusted" name="not-a-pin" version="1"/></trusted-artifacts>
   </configuration>
   <components>
      <component group="org.example" name="zeta" version="2.0">
         <artifact name="zeta-2.0.jar"><sha256 value="00"/></artifact>
      </component>
      <component  version="1.0"
         name="alpha" group="org.example"/>
      <component group="org.example" name="moving" version="1.0-SNAPSHOT"></component>
      <component group="org.example" name="unversioned"></component>
      <component group="org.example" name="cut""#;
        assert_eq!(Maven.locked("verification-metadata.xml", body), [found("org.example:alpha", "1.0"), found("org.example:zeta", "2.0")]);
    }

    #[test]
    fn gradle_cache() {
        let c = |p: &str| Maven.cached(&GRADLE, p, b"");
        for file in ["lib-1.0.jar", "lib-release.aar", "lib.klib"] {
            assert_eq!(c(&format!("org.example/lib/1.0/0a1b/{file}")), Some(found("org.example:lib", "1.0")));
        }
        for p in [
            "org.example/lib/1.0/0a1b/lib-1.0.pom",
            "org.example/lib/1.0/0a1b/lib-1.0.module",
            "org.example/lib/1.0/0a1b/lib-1.0-sources.jar",
            "org.example/lib/1.0/0a1b/lib-1.0-javadoc.jar",
            "org.example/lib/1.0-SNAPSHOT/0a1b/lib-1.0-SNAPSHOT.jar",
            "org.example/lib/1.0/lib-1.0.jar",
            "org.example/lib/1.0/0a1b/more/lib-1.0.jar",
        ] {
            assert_eq!(c(p), None, "{p}");
        }
    }

    #[test]
    fn maven_folder_counts_downloads_only() {
        let c = |p, b: &str| Maven.cached(&M2, p, b.as_bytes());
        let note = "org/example/deep/lib/1.0/_remote.repositories";
        let downloaded = "#Comment\r\nlib-1.0.pom>central=\r\nlib-1.0.jar>central=\r\n";
        assert_eq!(c(note, downloaded), Some(found("org.example.deep:lib", "1.0")));
        for body in ["lib-1.0.jar>=\nlib-1.0.pom>=\n", "lib-1.0.pom>central=\n", "lib-1.0-sources.jar>central=\n", ""] {
            assert_eq!(c(note, body), None, "{body}");
        }
        // Without the note there is no telling.
        assert_eq!(c("org/example/lib/1.0/lib-1.0.jar", downloaded), None);
        assert_eq!(c("lib/1.0/_remote.repositories", downloaded), None);
        assert_eq!(c("org/example/lib/1.0-SNAPSHOT/_remote.repositories", downloaded), None);
    }
}

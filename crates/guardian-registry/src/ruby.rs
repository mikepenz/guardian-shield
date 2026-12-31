//! RubyGems, used by gem and Bundler: the compact index and gem downloads.
//!
//! The older indexes (`/specs.4.8.gz`, `/quick/Marshal.4.8/…`, `/api/v1/dependencies`) pass unchanged. They only
//! describe gems, and every download of a gem is dated by the compact index, whatever led the client to it.

mod etag;
mod local;
mod repositories;
mod version;

mod pins;
use crate::{Address, Algorithm, Cache, Ecosystem, Listing, Open, Pin, Proof, Registry, Release, Request, text};
use std::cmp::Ordering;

pub struct Ruby;

const HOSTS: [&str; 2] = ["rubygems.org", "index.rubygems.org"];
const ALIASES: [(&str, &str); 3] =
    [("api.rubygems.org", "rubygems.org"), ("www.rubygems.org", "rubygems.org"), ("bundler.rubygems.org", "rubygems.org")];

/// Words that a platform such as `x86_64-linux-musl` or `universal-java-11` can have for its system.
const SYSTEMS: [&str; 15] = [
    "linux",
    "darwin",
    "java",
    "jruby",
    "mingw",
    "mswin",
    "freebsd",
    "openbsd",
    "netbsdelf",
    "solaris",
    "aix",
    "cygwin",
    "macruby",
    "dalvik",
    "dotnet",
];
const PROCESSORS: [&str; 17] = [
    "x86",
    "x64",
    "amd64",
    "i386",
    "i486",
    "i586",
    "i686",
    "arm",
    "aarch64",
    "universal",
    "powerpc",
    "ppc",
    "sparc",
    "s390",
    "riscv",
    "mips",
    "loongarch",
];
const LIBRARIES: [&str; 6] = ["gnu", "musl", "eabi", "android", "ucrt", "uclibc"];

/// Whether a text is the platform at the end of a gem file name. Content addressed gems have a part of their own
/// checksum in that place.
fn is_platform(text: &str) -> bool {
    if (8..=64).contains(&text.len()) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return true;
    }
    let number = |p: &str| p.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'_');
    // Also `wasi` and `unknown`, which have no version.
    let system = |p: &str| matches!(p, "wasi" | "unknown") || SYSTEMS.iter().any(|s| p.strip_prefix(s).is_some_and(number));
    let processor = |p: &str| PROCESSORS.iter().any(|c| p.starts_with(c));
    let last = |p: &str| !p.is_empty() && (number(p) || LIBRARIES.iter().any(|l| p.starts_with(l)));
    let parts: Vec<&str> = text.splitn(4, '-').collect();
    match parts[..] {
        [s] => system(s),
        [a, b] => processor(a) && system(b) || system(a) && last(b),
        [p, s, l] => processor(p) && system(s) && last(l),
        _ => false,
    }
}

/// The characters of a gem name. None of them needs escaping in an address.
fn named(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// The name and `version[-platform]` of `name-version[-platform]`, as gem files are named.
///
/// Names can have hyphens and digits, and so can platforms. The first hyphen that is followed by a version, and then
/// by nothing or a platform, is taken. A reading that is wrong can only refuse a file, never let one through: the
/// listing of the name has to have exactly this rest, and its checksum has to match what is downloaded.
fn split(stem: &str) -> Option<(&str, &str)> {
    stem.match_indices('-').map(|(i, _)| (&stem[..i], &stem[i + 1..])).find(|(name, rest)| {
        let (version, platform) = rest.split_once('-').map_or((*rest, None), |(v, p)| (v, Some(p)));
        named(name) && version::is_release(version) && platform.is_none_or(is_platform)
    })
}

/// The version without the platform.
fn number(rest: &str) -> &str {
    rest.split_once('-').map_or(rest, |(v, _)| v)
}

/// One line of the compact index: `version[-platform] dependencies|requirements`.
struct Line<'a> {
    /// `version[-platform]`
    rest: &'a str,
    requirements: &'a str,
}

impl<'a> Line<'a> {
    /// Read the way Bundler does it, which skips white space before the version.
    fn read(line: &'a str) -> Option<Self> {
        let rest = line.split_ascii_whitespace().next()?;
        version::is_release(number(rest)).then(|| Self { rest, requirements: line.split_once('|').map_or("", |(_, r)| r) })
    }
    fn requirement(&self, name: &str) -> Option<&'a str> {
        self.requirements.split(',').find_map(|r| r.trim().strip_prefix(name)?.strip_prefix(':'))
    }
}

/// Where the lines of versions start: after the first `---`, or at the start if there is none.
fn start(body: &[u8]) -> usize {
    let mut at = 0;
    for line in body.split_inclusive(|b| *b == b'\n') {
        at += line.len();
        if line.strip_suffix(b"\n").unwrap_or(line) == b"---" {
            return at;
        }
    }
    0
}

/// The lines of versions, as they are in the body.
fn lines(body: &[u8]) -> impl Iterator<Item = &[u8]> {
    body[start(body)..].split_inclusive(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty())
}

impl Ecosystem for Ruby {
    fn id(&self) -> &'static str {
        "rubygems"
    }
    fn name(&self) -> &'static str {
        "Ruby"
    }
    fn osv(&self) -> &'static str {
        "RubyGems"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn aliases(&self) -> &'static [(&'static str, &'static str)] {
        &ALIASES
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["Gemfile", "gems.rb"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, _path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(text)
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        version::compare(a, b)
    }
    /// A letter makes a preview, and Gem::Version reads a hyphen as `.pre.`.
    fn is_preview(&self, version: &str) -> bool {
        version.contains(|c: char| c.is_ascii_alphabetic() || c == '-')
    }

    fn page(&self, package: &str, version: &str) -> String {
        let versions = if version.is_empty() { "" } else { "versions" };
        crate::address("https://rubygems.org/gems", &[package, versions, version])
    }

    /// All hosts serve the same paths. The file of an artifact is its name without the name of the gem, which is how
    /// the listing knows it.
    fn classify(&self, _host: &str, path: &str) -> Request {
        let path = &path[1..];
        if let Some(name) = path.strip_prefix("info/") {
            // The server answers with a slash at the end too.
            let name = name.strip_suffix('/').unwrap_or(name);
            return if named(name) { Request::Listing { package: name.into(), checksum: None } } else { Request::Unrecognized };
        }
        if !path.to_ascii_lowercase().ends_with(".gem") {
            return Request::Other;
        }
        let stem = path.strip_prefix("gems/").or_else(|| path.strip_prefix("downloads/")).and_then(|f| f.strip_suffix(".gem"));
        match stem.and_then(split) {
            Some((name, rest)) => Request::Artifact { package: name.into(), version: number(rest).into(), file: format!("{rest}.gem") },
            None => Request::Unrecognized,
        }
    }

    fn file_anywhere(&self, path: &str) -> Option<Request> {
        let file = path.rsplit('/').next()?;
        file.to_ascii_lowercase().ends_with(".gem").then(|| self.classify(HOSTS[0], &format!("/gems/{file}")))
    }

    fn listing_url(&self, package: &str) -> Option<(&'static str, String)> {
        named(package).then(|| ("index.rubygems.org", format!("/info/{package}")))
    }

    fn parse(&self, body: &[u8]) -> Option<Listing> {
        let releases = lines(body).map(|line| {
            let line = Line::read(std::str::from_utf8(line).ok()?.trim_end())?;
            let published = line.requirement("created_at").and_then(text::rfc3339);
            Some(Release { version: number(line.rest).into(), file: Some(format!("{}.gem", line.rest)), published })
        });
        Some(Listing { last_change: None, releases: releases.collect::<Option<_>>()? })
    }

    fn hide(&self, body: &[u8], hidden: &[bool]) -> Option<Vec<u8>> {
        let mut out = body[..start(body)].to_vec();
        lines(body).zip(hidden).filter(|(_, h)| !**h).for_each(|(line, _)| out.extend_from_slice(line));
        Some(out)
    }

    fn etag(&self, body: &[u8]) -> Option<String> {
        Some(etag::md5(body))
    }

    fn proof(&self, listing: &[u8], _package: &str, _version: &str, file: &str) -> Option<Proof> {
        let rest = file.strip_suffix(".gem")?;
        let line = lines(listing).filter_map(|l| Line::read(std::str::from_utf8(l).ok()?.trim_end())).find(|l| l.rest == rest)?;
        let digest = text::hex(line.requirement("checksum")?).filter(|d| d.len() == 32)?;
        Some(Proof { algorithm: Algorithm::Sha256, digest, signature: None })
    }

    fn registries(&self) -> &'static [Registry] {
        &[Registry { name: "RubyGems", hosts: &HOSTS }]
    }
    /// Gems and indexes. Search, the pages for people and the interfaces for accounts stay with the public registry.
    fn mirror_path(&self, host: &str, path: &str) -> Option<String> {
        match crate::classify(self, host, path) {
            Request::Listing { .. } => Some(path[1..].split('?').next()?.to_owned()),
            // Mirrors keep files in one place.
            Request::Artifact { .. } => Some(format!("gems/{}", path.split('?').next()?.rsplit('/').next()?)),
            Request::Other => {
                let index = ["/versions", "/names", "/specs.", "/latest_specs.", "/prerelease_specs.", "/quick/", "/api/v1/dependencies"];
                index.iter().any(|i| path.starts_with(i)).then(|| path[1..].to_owned())
            }
            _ => None,
        }
    }

    fn lockfiles(&self) -> &'static [&'static str] {
        local::LOCKFILES
    }
    fn locked(&self, _file: &str, body: &[u8]) -> Vec<Pin> {
        local::locked(body)
    }
    fn caches(&self) -> &'static [Cache] {
        local::CACHES
    }
    fn cached(&self, cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        local::cached(cache, path)
    }

    fn is_settings(&self, file: &str) -> bool {
        repositories::is_settings(file)
    }
    fn hidden_settings(&self) -> &'static [&'static str] {
        repositories::PROJECT
    }
    fn home_settings(&self) -> &'static [&'static str] {
        repositories::HOME
    }
    fn repositories(&self, file: &str, body: &[u8]) -> Vec<Address> {
        repositories::repositories(file, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(package: &str, version: &str, file: &str) -> Request {
        Request::Artifact { package: package.into(), version: version.into(), file: file.into() }
    }

    #[test]
    fn requests() {
        let c = |p| crate::classify(&Ruby, "rubygems.org", p);
        let listing = |package: &str| Request::Listing { package: package.into(), checksum: None };
        for (path, expected) in [
            ("/info/RedCloth", listing("RedCloth")),
            ("/info/rake/", listing("rake")),
            ("/info/a/b", Request::Unrecognized),
            ("/info/a%20b", Request::Unrecognized),
            ("/gems/rake-13.4.2.gem", artifact("rake", "13.4.2", "13.4.2.gem")),
            ("/downloads/rake-13.4.2.gem?x=1", artifact("rake", "13.4.2", "13.4.2.gem")),
            ("/gems/rake%2d13.4.2.gem", artifact("rake", "13.4.2", "13.4.2.gem")),
            ("/versions", Request::Other),
            ("/names", Request::Other),
            ("/specs.4.8.gz", Request::Other),
            ("/latest_specs.4.8.gz", Request::Other),
            ("/quick/Marshal.4.8/rake-13.4.2.gemspec.rz", Request::Other),
            ("/api/v1/dependencies?gems=rake", Request::Other),
            ("/gems/rake", Request::Other),
            ("/gems/rake.gem", Request::Unrecognized),
            ("/gems/rake-13.4.2-ruby.gem", Request::Unrecognized),
            ("/gems/rake-13.4.2-.gem", Request::Unrecognized),
            ("/gems/-13.4.2.gem", Request::Unrecognized),
            ("/gems/rake-13.4.2.GEM", Request::Unrecognized),
            ("/gems/sub/rake-13.4.2.gem", Request::Unrecognized),
            ("/private/rake-13.4.2.gem", Request::Unrecognized),
            ("/gems/%2e%2e/rake-13.4.2.gem", Request::Unrecognized),
        ] {
            assert_eq!(c(path), expected, "{path}");
        }
        assert_eq!(Ruby.listing_url("rake"), Some(("index.rubygems.org", "/info/rake".into())));
        assert_eq!(Ruby.listing_url("a/b"), None);
    }

    #[test]
    fn names_and_platforms_of_gem_files() {
        for (stem, name, rest) in [
            ("nokogiri-1.16.0-arm64-darwin", "nokogiri", "1.16.0-arm64-darwin"),
            ("nokogiri-1.16.0-arm64-darwin-23", "nokogiri", "1.16.0-arm64-darwin-23"),
            ("nokogiri-1.16.0-x86_64-linux-musl", "nokogiri", "1.16.0-x86_64-linux-musl"),
            ("ffi-1.17.0-aarch64-mingw-ucrt", "ffi", "1.17.0-aarch64-mingw-ucrt"),
            ("sqlite3-1.4.0-x86-mswin32-60", "sqlite3", "1.4.0-x86-mswin32-60"),
            ("jruby-openssl-0.14.0-java", "jruby-openssl", "0.14.0-java"),
            ("a-1.0-universal-java-1.8", "a", "1.0-universal-java-1.8"),
            ("a-1.0-universal-darwin", "a", "1.0-universal-darwin"),
            ("a-1.0-x86_64-freebsd13", "a", "1.0-x86_64-freebsd13"),
            ("a-1.0-sparc-solaris2.8", "a", "1.0-sparc-solaris2.8"),
            ("a-1.0-arm-linux-eabihf", "a", "1.0-arm-linux-eabihf"),
            ("a-1.0-0f3a9c1b", "a", "1.0-0f3a9c1b"),
            ("iso-639-0.3.5", "iso-639", "0.3.5"),
            ("rack-2-factor-1.0.0.beta1", "rack-2-factor", "1.0.0.beta1"),
            ("md-2-html-1", "md-2-html", "1"),
            ("net-http2-0.18.0", "net-http2", "0.18.0"),
            ("x-1-java_tools-2.0", "x-1-java_tools", "2.0"),
        ] {
            assert_eq!(split(stem), Some((name, rest)), "{stem}");
        }
        for stem in ["rake", "rake-", "-1.0", "rake-v1", "a-1.0-windows", "a-1..0"] {
            assert_eq!(split(stem), None, "{stem}");
        }
    }

    #[test]
    fn files_of_other_servers() {
        let below = |p| crate::classify_below(&Ruby, "/api/gems/team/", p);
        assert_eq!(below("/api/gems/team/gems/a-1.0.gem"), artifact("a", "1.0", "1.0.gem"));
        assert_eq!(below("/api/gems/team/info/a"), Request::Listing { package: "a".into(), checksum: None });
        assert_eq!(below("/files/a-1.0.gem"), artifact("a", "1.0", "1.0.gem"));
        assert_eq!(below("/api/gems/team/gems/odd.gem"), Request::Unrecognized);
        assert_eq!(below("/api/gems/team/api/v1/search.json"), Request::Other);
    }

    const BODY: &[u8] = b"---\n1.0.0 |checksum:00000000000000000000000000000000000000000000000000000000000000ff,ruby:>= 2.3,created_at:2024-01-01T00:00:00Z\n1.1.0 dep:>= 1&< 2,other:~> 3|checksum:01,created_at:2026-12-20T00:00:00Z\n1.1.0-arm64-darwin dep:>= 0|checksum:\n2.0.0.rc1 |ruby:>= 3.0\n";

    #[test]
    fn hides_lines_and_keeps_the_rest_as_it_is() {
        let l = Ruby.parse(BODY).unwrap();
        let found: Vec<_> = l.releases.iter().map(|r| (r.version.as_str(), r.file.as_deref().unwrap(), r.published)).collect();
        assert_eq!(
            found,
            [
                ("1.0.0", "1.0.0.gem", Some(1_704_067_200)),
                ("1.1.0", "1.1.0.gem", Some(1_797_724_800)),
                ("1.1.0", "1.1.0-arm64-darwin.gem", None),
                ("2.0.0.rc1", "2.0.0.rc1.gem", None),
            ]
        );
        assert_eq!(Ruby.hide(BODY, &[false; 4]).unwrap(), BODY);
        assert_eq!(Ruby.hide(BODY, &[true; 4]).unwrap(), b"---\n");
        let out = Ruby.hide(BODY, &[false, true, false, true]).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("---\n1.0.0 |") && text.ends_with("1.1.0-arm64-darwin dep:>= 0|checksum:\n") && text.lines().count() == 3);
    }

    #[test]
    fn a_checksum_belongs_to_one_platform() {
        let proof = |file| Ruby.proof(BODY, "a", "1.0.0", file);
        assert_eq!(proof("1.0.0.gem").unwrap().digest[31], 255);
        for file in ["1.1.0.gem", "1.1.0-arm64-darwin.gem", "2.0.0.rc1.gem", "1.0.0-java.gem", "1.0.0"] {
            assert_eq!(proof(file), None, "{file}");
        }
    }

    #[test]
    fn reads_only_the_compact_index() {
        // Bundler takes these lines as versions too.
        assert_eq!(Ruby.parse(b"  9.0 |x:1\n").unwrap().releases[0].version, "9.0");
        assert_eq!(Ruby.parse(b"meta\n---\n1.0 |x:1\r\n").unwrap().releases.len(), 1);
        assert_eq!(Ruby.parse(b"---\n").unwrap().releases, []);
        for body in [&b"<html>"[..], b"---\n1.0 |a:1\n<html>\n", b"---\n---\n", b"---\n\xff |a:1\n", b"null"] {
            assert_eq!(Ruby.parse(body), None, "{body:?}");
        }
    }

    #[test]
    fn mirrors_and_pages() {
        let m = |h, p| Ruby.mirror_path(h, p);
        assert_eq!(m("index.rubygems.org", "/info/rake").unwrap(), "info/rake");
        assert_eq!(m("rubygems.org", "/downloads/rake-1.0.gem").unwrap(), "gems/rake-1.0.gem");
        assert_eq!(m("index.rubygems.org", "/versions").unwrap(), "versions");
        assert_eq!(m("rubygems.org", "/api/v1/dependencies?gems=a").unwrap(), "api/v1/dependencies?gems=a");
        assert_eq!(m("rubygems.org", "/api/v1/gems/rake.json"), None);
        assert_eq!(m("rubygems.org", "/gems/rake"), None);
        assert_eq!(Ruby.page("rake", "13.4.2"), "https://rubygems.org/gems/rake/versions/13.4.2");
        assert_eq!(Ruby.page("rake", ""), "https://rubygems.org/gems/rake");
    }
}

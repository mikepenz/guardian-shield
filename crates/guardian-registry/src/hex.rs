//! Elixir and Erlang packages from `repo.hex.pm`, used by `mix` and `rebar3`.
//!
//! The list of a package is signed by Hex, so nothing can be left out of it: a tool chooses a version from it, and the
//! download is refused or not.
//!
//! A download is dated by the `Last-Modified` of the archive, which Hex sets and does not document. It changes when a
//! version is published anew, which Hex allows for a short time.

mod pins;
use crate::{Cache, Dates, Ecosystem, Listing, Open, Pin, Read, Registry, Request, address, text};
use std::cmp::Ordering;

pub struct Hex;

const HOSTS: [&str; 1] = ["repo.hex.pm"];
/// Real lockfiles are a few hundred KB.
const LARGEST: usize = 8 << 20;
const PINS: usize = 20_000;

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `name-1.0.0` from a file `name-1.0.0.tar`. Names have no `-`.
fn split(file: &str) -> Option<(&str, &str)> {
    let (name, version) = file.strip_suffix(".tar")?.split_once('-')?;
    (is_name(name) && Hex.is_version(version)).then_some((name, version))
}

fn archive(file: &str) -> Request {
    match split(file) {
        Some((name, version)) => Request::Artifact { package: name.into(), version: version.into(), file: file.into() },
        None => Request::Unrecognized,
    }
}

fn pin(name: &str, version: &str) -> Option<Pin> {
    (is_name(name) && Hex.is_version(version)).then(|| Pin { package: name.into(), version: version.into() })
}

/// The text between the next two quotes, and what follows.
fn quoted(text: &str) -> Option<(&str, &str)> {
    text.split_once('"')?.1.split_once('"')
}

/// One line of `mix.lock`: `"app": {:hex, :name, "1.0.0", "…", [:mix], […], "hexpm", "…"},`.
fn mix(line: &str) -> Option<Pin> {
    let entry = line.split_once("{:hex, :")?.1;
    let (name, rest) = entry.split_once(',')?;
    let (version, rest) = quoted(rest)?;
    // The repository follows the list of what the package needs. Older lines have none.
    let repository = rest.rsplit_once(']').and_then(|(_, after)| quoted(after)).map(|(name, _)| name);
    if repository.is_some_and(|name| name != "hexpm") {
        return None;
    }
    pin(name.trim_matches('"'), version)
}

/// Every `{pkg,<<"name">>,<<"1.0.0">>}` of `rebar.lock`, which can be spread over lines.
fn rebar(text: &str) -> impl Iterator<Item = Pin> {
    text.split("{pkg,").skip(1).filter_map(|entry| {
        let (name, rest) = quoted(entry)?;
        pin(name, quoted(rest)?.0)
    })
}

const fn cache(folder: &'static str) -> Cache {
    Cache { folder, depth: 0, read: Read::Nothing }
}

impl Ecosystem for Hex {
    fn id(&self) -> &'static str {
        "hex"
    }
    fn name(&self) -> &'static str {
        "Hex"
    }
    fn osv(&self) -> &'static str {
        "Hex"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &HOSTS
    }
    fn manifests(&self) -> &'static [&'static str] {
        &["mix.exs", "rebar.config"]
    }
    fn declares(&self, path: &str) -> bool {
        pins::declares(path.rsplit('/').next().unwrap_or_default())
    }
    fn unpinned(&self, path: &str, text: &str) -> Vec<Open> {
        pins::unpinned(path, text)
    }

    fn classify(&self, _host: &str, path: &str) -> Request {
        let parts: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        match parts[..] {
            ["tarballs", file] | ["repos", "hexpm", "tarballs", file] => archive(file),
            // An organization's own packages are not public, and their names say nothing about the public ones.
            ["repos", organization, "tarballs", _] if organization != "hexpm" => Request::Other,
            _ if path.ends_with(".tar") => Request::Unrecognized,
            _ => Request::Other,
        }
    }

    fn normalize(&self, package: &str) -> String {
        package.to_owned()
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        match (semver::Version::parse(a), semver::Version::parse(b)) {
            (Ok(a), Ok(b)) => a.cmp_precedence(&b),
            _ => text::dotted(a, b),
        }
    }
    fn is_version(&self, version: &str) -> bool {
        version.len() <= 128 && semver::Version::parse(version).is_ok()
    }
    fn is_preview(&self, version: &str) -> bool {
        version.split('+').next().is_some_and(|v| v.contains('-'))
    }

    fn page(&self, package: &str, version: &str) -> String {
        address("https://hex.pm/packages", &[package, version])
    }
    // The list is signed: it is passed on as it is, and every download tells its own date.
    fn listing_url(&self, _package: &str) -> Option<(&'static str, String)> {
        None
    }
    fn dates(&self) -> Dates {
        Dates::Probe
    }
    fn probe_path(&self, listing_path: &str, _package: &str, _version: &str) -> Option<String> {
        Some(listing_path.to_owned())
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
        &["mix.lock", "rebar.lock"]
    }
    fn locked(&self, file: &str, body: &[u8]) -> Vec<Pin> {
        if body.len() > LARGEST {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(body);
        let mut pins: Vec<_> =
            if file == "rebar.lock" { rebar(&text).take(PINS).collect() } else { text.lines().filter_map(mix).take(PINS).collect() };
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    // Of `mix`, in its usual place and in that of the XDG folders, and of `rebar3`.
    fn caches(&self) -> &'static [Cache] {
        const CACHES: [Cache; 3] =
            [cache(".hex/packages/hexpm"), cache(".cache/hex/packages/hexpm"), cache(".cache/rebar3/hex/hexpm/packages")];
        &CACHES
    }
    fn cached(&self, _cache: &Cache, path: &str, _body: &[u8]) -> Option<Pin> {
        split(path).and_then(|(name, version)| pin(name, version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(path: &str) -> Request {
        crate::classify(&Hex, "repo.hex.pm", path)
    }

    #[test]
    fn knows_every_path_to_an_archive() {
        let file =
            |version: &str| Request::Artifact { package: "jason".into(), version: version.into(), file: format!("jason-{version}.tar") };
        assert_eq!(what("/tarballs/jason-1.4.4.tar"), file("1.4.4"));
        assert_eq!(what("/repos/hexpm/tarballs/jason-1.5.0-alpha.2.tar"), file("1.5.0-alpha.2"));
        for pass in ["/packages/jason", "/names", "/versions", "/public_key", "/repos/acme/tarballs/jason-1.4.4.tar"] {
            assert_eq!(what(pass), Request::Other, "{pass}");
        }
        for odd in ["//tarballs/jason-1.4.4.tar", "/tarballs/jason.tar", "/tarballs/jason-1.4.tar", "/x/jason-1.4.4.tar"] {
            assert_eq!(what(odd), Request::Unrecognized, "{odd}");
        }
    }

    fn found(file: &str, body: &str) -> Vec<(String, String)> {
        Hex.locked(file, body.as_bytes()).into_iter().map(|p| (p.package, p.version)).collect()
    }
    fn pair(package: &str, version: &str) -> (String, String) {
        (package.into(), version.into())
    }

    #[test]
    fn reads_lockfiles_and_the_caches() {
        let lock = r#"%{
  "jason": {:hex, :jason, "1.4.4", "b922", [:mix], [{:decimal, "~> 1.0 or ~> 2.0", [hex: :decimal, repo: "hexpm", optional: true]}], "hexpm", "c5eb"},
  "app_name": {:hex, :"pkg_name", "2.0.0", "aa", [:rebar3], [], "hexpm", "bb"},
  "old": {:hex, :old, "0.1.0", "aa", [:mix], []},
  "private": {:hex, :private, "1.0.0", "aa", [:mix], [{:jason, "~> 1.0", [hex: :jason, repo: "hexpm"]}], "hexpm:acme", "bb"},
  "git": {:git, "https://github.com/a/b.git", "0000", []},
}
"#;
        assert_eq!(found("mix.lock", lock), [pair("jason", "1.4.4"), pair("old", "0.1.0"), pair("pkg_name", "2.0.0")]);
        let lock = "{\"1.2.0\",\n[{<<\"certifi\">>,{pkg,<<\"certifi\">>,<<\"2.12.0\">>},0},\n {<<\"a\">>,\n  {pkg,<<\"b\">>,\n       <<\"1.0.0\">>},\n  0},\n {<<\"g\">>,{git,\"https://x\",{ref,\"0\"}},0}]}.\n[{pkg_hash,[{<<\"certifi\">>, <<\"AB\">>}]}].";
        assert_eq!(found("rebar.lock", lock), [pair("b", "1.0.0"), pair("certifi", "2.12.0")]);
        let cache = &Hex.caches()[0];
        assert_eq!(Hex.cached(cache, "jason-1.4.4.tar", b""), pin("jason", "1.4.4"));
        assert_eq!(Hex.cached(cache, "jason-1.4.4.tar.etag", b""), None);
    }
}

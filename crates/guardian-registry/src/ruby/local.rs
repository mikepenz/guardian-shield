//! What gem and Bundler have on this Mac already: lockfiles and the gem files they downloaded.

use super::{HOSTS, number, split};
use crate::{Address, Cache, Pin, Read};

pub(super) const LOCKFILES: &[&str] = &["Gemfile.lock", "gems.locked"];

const fn gems(folder: &'static str, depth: usize) -> Cache {
    Cache { folder, depth, read: Read::Nothing }
}

/// Bundler and the cache that all Rubies share have gem files in these, or in a folder per server below them.
const SHARED: [&str; 2] = [".cache/gem/gems", ".bundle/cache/gems"];

/// The others are the places of installed gems, of the system's Ruby and of the usual version managers. Each keeps
/// the files in a folder named `cache`.
pub(super) const CACHES: &[Cache] = &[
    gems(SHARED[0], 1),
    gems(SHARED[1], 1),
    gems(".gem", 3),
    gems(".local/share/gem", 3),
    gems(".rvm/gems", 2),
    gems(".rbenv/versions", 6),
    gems(".rubies", 6),
    gems(".asdf/installs/ruby", 6),
    gems(".local/share/mise/installs/ruby", 6),
];

pub(super) fn cached(cache: &Cache, path: &str) -> Option<Pin> {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let gems = if SHARED.contains(&cache.folder) {
        // Folders of other servers are next to those of RubyGems.
        folder.is_empty() || folder.starts_with("rubygems.org.") && !folder.contains('/')
    } else {
        folder.rsplit('/').next() == Some("cache")
    };
    let (name, rest) = split(file.strip_suffix(".gem").filter(|_| gems)?)?;
    Some(Pin { package: name.into(), version: number(rest).into() })
}

fn public(remote: &str) -> bool {
    Address::parse(remote)
        .is_some_and(|a| a.path == "/" && (HOSTS.contains(&a.host.as_str()) || super::ALIASES.iter().any(|(h, _)| *h == a.host)))
}

/// The specs of each `GEM` section whose remote is RubyGems. Gems from Git, folders and other servers are left out.
pub(super) fn locked(body: &[u8]) -> Vec<Pin> {
    let (mut pins, mut section, mut here) = (Vec::new(), Vec::new(), false);
    let mut gems = false;
    // The extra header at the end closes the last section.
    for line in std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}').lines().chain(["END"]) {
        if !line.is_empty() && !line.starts_with(' ') {
            if here {
                pins.append(&mut section);
            }
            section.clear();
            (gems, here) = (line.trim_end() == "GEM", false);
        } else if !gems {
        } else if let Some(remote) = line.strip_prefix("  remote: ") {
            here |= public(remote);
        } else if let Some(spec) = line.strip_prefix("    ").filter(|s| !s.starts_with(' '))
            && let Some((name, rest)) = spec.trim_end().split_once(" (")
            && let Some(rest) = rest.strip_suffix(')')
        {
            section.push(Pin { package: name.into(), version: number(rest).into() });
        }
    }
    pins.sort_unstable();
    pins.dedup();
    pins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(package: &str, version: &str) -> Pin {
        Pin { package: package.into(), version: version.into() }
    }

    #[test]
    fn lockfile_pins_only_rubygems() {
        let body = "GIT\n  remote: https://github.com/x/forked.git\n  revision: abc\n  specs:\n    forked (1.0)\n\n\
            PATH\n  remote: .\n  specs:\n    local (0.1.0)\n\n\
            GEM\n  remote: https://rubygems.org/\n  specs:\n    nokogiri (1.16.0-arm64-darwin)\n      racc (~> 1.4)\n    nokogiri (1.16.0-x86_64-linux)\n    racc (1.8.1)\n\n\
            GEM\n  remote: https://gems.corp.test/\n  specs:\n    private (1.0)\n\n\
            GEM\n  remote: https://rubygems.org.corp.test/\n  specs:\n    other (1.0)\n\n\
            PLATFORMS\n  arm64-darwin-23\n\nDEPENDENCIES\n  racc\n\nCHECKSUMS\n    checked (1.0) sha256=00\n\nBUNDLED WITH\n    2.5.0\n\n\
            GEM\n  remote: http://rubygems.org/\n  remote: https://gems.corp.test/\n  specs:\n    last (2.0.0.rc1)\n";
        let expected = [pin("last", "2.0.0.rc1"), pin("nokogiri", "1.16.0"), pin("racc", "1.8.1")];
        assert_eq!(locked(body.as_bytes()), expected);
        assert_eq!(locked(body.replace('\n', "\r\n").as_bytes()), expected);
    }

    #[test]
    fn cached_gems() {
        let found = |folder: &str, path| cached(CACHES.iter().find(|c| c.folder == folder).unwrap(), path);
        for (folder, path) in [
            (".gem", "ruby/3.4.0/cache/a-b-1.0-arm64-darwin.gem"),
            (".rbenv/versions", "3.4.1/lib/ruby/gems/3.4.0/cache/a-b-1.0.gem"),
            (".rvm/gems", "ruby-3.4.1@app/cache/a-b-1.0.gem"),
            (".cache/gem/gems", "a-b-1.0.gem"),
            (".bundle/cache/gems", "rubygems.org.443.0123456789abcdef/a-b-1.0.gem"),
        ] {
            assert_eq!(found(folder, path), Some(pin("a-b", "1.0")), "{folder} {path}");
        }
        for (folder, path) in [
            (".gem", "ruby/3.4.0/gems/x/test/fixtures/a-1.0.gem"),
            (".gem", "ruby/3.4.0/cache/a-1.0.gemspec"),
            (".bundle/cache/gems", "gems.corp.test.443.0123/a-1.0.gem"),
            (".cache/gem/gems", "rubygems.org.443.0/x/a-1.0.gem"),
        ] {
            assert_eq!(found(folder, path), None, "{folder} {path}");
        }
    }
}

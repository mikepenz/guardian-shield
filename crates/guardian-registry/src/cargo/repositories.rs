//! The registries that the settings and lockfiles of Cargo name. Only those with a sparse index are web servers that
//! serve crates one by one, so an index in a Git repository does not count.

use crate::{Address, addresses};
use guardian_format::toml;

/// Cargo takes the first of them that is there.
pub(super) const FILES: &[&str] = &[".cargo/config.toml", ".cargo/config"];

pub(super) fn repositories(file: &str, body: &[u8]) -> Vec<Address> {
    let text = std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    let sparse = |value: &str| value.strip_prefix("sparse+").map(str::to_owned);
    match file {
        "config.toml" | "config" => {
            let named = |name: &str| {
                name.starts_with("registries.") && name.ends_with(".index") || name.starts_with("source.") && name.ends_with(".registry")
            };
            addresses(toml(text).0.iter().filter(|(n, _)| named(n)).filter_map(|(_, v)| sparse(v)))
        }
        "Cargo.lock" => addresses(text.lines().filter_map(|l| sparse(l.strip_prefix("source = \"")?.trim_end().trim_end_matches('"')))),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        repositories(file, body.as_bytes()).iter().map(Address::to_string).collect()
    }

    #[test]
    fn settings_and_lockfiles() {
        let config = r#"[registry]
default = "corp"
token = "x"
[registries.corp]
index = "sparse+https://a.test/api/cargo/index/"
[registries]
other = { index = "sparse+http://b.test:8000" }
git = { index = "https://no.test/index.git" }
[source.crates-io]
replace-with = "mirror"
[source.mirror]
registry = "sparse+https://c.test/index/"
[source.old]
registry = "https://github.com/rust-lang/crates.io-index"
[source.local]
directory = "vendor"
[net]
index = "sparse+https://no.test"
"#;
        let expected = ["http://b.test:8000/", "https://a.test/api/cargo/index/", "https://c.test/index/"];
        assert_eq!(found("config.toml", config), expected);
        assert_eq!(found("config", "registries.a.index = \"sparse+https://a.test\""), ["https://a.test/"]);
        let lock = "[[package]]\nsource = \"sparse+https://a.test/index/\"\n[[package]]\r\nsource = \"sparse+https://index.crates.io/\"\r\n[[package]]\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n[[package]]\nsource = \"git+https://no.test/x#abc\"\n[[package]]\nsource = \"sparse+https://a.test/index/\"\n";
        assert_eq!(found("Cargo.lock", lock), ["https://a.test/index/", "https://index.crates.io/"]);
    }
}

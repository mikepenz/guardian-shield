//! The settings of pip, from the file of the Mac and then those of the person, the way pip puts them together.

pub mod connection;
pub mod index;

use super::proxy::Proxy;
use crate::Mac;
use guardian_format::pip;
use std::{io, path::PathBuf};

pub struct Pip(Vec<(String, String)>);

impl Pip {
    fn files(mac: &Mac) -> Vec<PathBuf> {
        if mac.home.is_none() {
            return Vec::new();
        }
        // Only one of the two current places is read.
        let current =
            if mac.has("Library/Application Support/pip") { "Library/Application Support/pip/pip.conf" } else { ".config/pip/pip.conf" };
        let own = [".pip/pip.conf", current].into_iter().filter_map(|f| mac.home(f));
        std::iter::once(PathBuf::from("/Library/Application Support/pip/pip.conf")).chain(own).collect()
    }

    pub fn there(mac: &Mac) -> bool {
        ["pip3", "pip"].iter().any(|p| mac.program(p).is_some()) || Self::files(mac).iter().any(|f| mac.path(f).exists())
    }

    pub fn read(mac: &Mac) -> io::Result<Self> {
        let mut all = Vec::new();
        for file in Self::files(mac) {
            if let Some(text) = mac.read(file)? {
                all.extend(pip(&text));
            }
        }
        Ok(Self(all))
    }

    /// The entries of a setting that takes several, as `pip install` sees them.
    pub fn list(&self, name: &str) -> Vec<&str> {
        let last = |section: &str| self.0.iter().rev().find(|(n, _)| n.split_once('.') == Some((section, name))).map(|(_, v)| v.as_str());
        last("install").or_else(|| last("global")).unwrap_or_default().split_whitespace().collect()
    }
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    if !Pip::there(mac) {
        return Ok(Vec::new());
    }
    let pip = Pip::read(mac)?;
    Ok(pip.list("proxy").into_iter().filter_map(|address| Proxy::new("pip", address)).collect())
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    const OWN: &str = "me/.config/pip/pip.conf";

    #[test]
    fn finds_hosts_that_pip_trusts_blindly() {
        let id = "tools-pip-connection";
        for (text, wanted) in [
            ("", Good),
            ("[global]\ntrusted-host = a.test\n", Bad),
            ("[install]\ntrusted-host =\n  localhost\n  a.test\n", Bad),
            ("[global]\ntrusted-host = localhost 127.0.0.1\n", Good),
            ("[freeze]\ntrusted-host = a.test\n", Good),
        ] {
            assert_eq!(Person::with(&[(OWN, text)]).check(id).unwrap().0, wanted, "{text}");
        }
    }

    #[test]
    fn finds_indexes_that_are_mixed() {
        let id = "tools-pip-index";
        let text = "[global]\nextra-index-url = https://a.test/simple https://b.test/simple\n";
        let (state, found) = Person::with(&[(OWN, text)]).check(id).unwrap();
        assert!(state == Weak && found.contains("a.test and 1 more"), "{found}");
        assert_eq!(Person::with(&[(OWN, "[global]\nindex-url = https://a.test/simple\n")]).check(id).unwrap().0, Good);
    }

    #[test]
    fn puts_the_files_together_like_pip() {
        let id = "tools-pip-index";
        let mac = ("Library/Application Support/pip/pip.conf", "[global]\nextra-index-url = https://a.test\n");
        assert_eq!(Person::with(&[mac]).check(id).unwrap().0, Weak);
        assert_eq!(Person::with(&[mac, (OWN, "[global]\nextra-index-url =\n")]).check(id).unwrap().0, Good, "the person wins");
        let other = ("me/Library/Application Support/pip/pip.conf", "[global]\ntimeout = 3\n");
        assert_eq!(Person::with(&[other, (OWN, "[global]\nextra-index-url = https://a.test\n")]).check(id).unwrap().0, Good, "not read");
        assert_eq!(Person::with(&[("me/.pip/pip.conf", "[global]\nextra-index-url = https://a.test\n")]).check(id).unwrap().0, Weak);
    }
}

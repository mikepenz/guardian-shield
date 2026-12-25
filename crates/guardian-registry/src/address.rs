//! The address of a repository that a settings file or a lockfile names.

use std::{fmt, net::IpAddr};

/// Never holds a login: what stands before the host, and everything after `?` or `#`, is dropped when it is read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    pub secure: bool,
    /// Lower case. An IPv6 address has no brackets.
    pub host: String,
    pub port: u16,
    /// Starts and ends with `/`.
    pub path: String,
}

impl Address {
    /// `None` for everything that is no plain web address, such as one with a variable in it.
    pub fn parse(text: &str) -> Option<Self> {
        let (scheme, rest) = text.trim().split_once("://")?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let (server, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        // A login with one of these signs in its password. Half of it would pass for the host. A scope has its sign first.
        if !server.contains('@') && path.split('/').any(|p| p.find('@').is_some_and(|i| i > 0)) {
            return None;
        }
        let path = path.split(['?', '#']).next()?;
        let server = server.rsplit('@').next()?;
        let usual = if secure { 443 } else { 80 };
        let (host, port) = match server.strip_prefix('[') {
            Some(v6) => {
                let (host, port) = v6.split_once(']')?;
                (
                    host.parse::<std::net::Ipv6Addr>().ok()?.to_string(),
                    if port.is_empty() { usual } else { port.strip_prefix(':')?.parse().ok()? },
                )
            }
            None => {
                let (host, port) = server.split_once(':').map_or(Some((server, usual)), |(h, p)| Some((h, p.parse().ok()?)))?;
                (host.trim_end_matches('.').to_ascii_lowercase(), port)
            }
        };
        let named = host.contains(':')
            || host.split('.').all(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        let plain = path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-._~%+@,=:!".contains(&b))
            && !path.split('/').any(|p| p == "." || p == "..");
        (named && plain && port != 0).then(|| Self { secure, host, port, path: format!("{}/", path.trim_end_matches('/')) })
    }

    /// Whether it is on this Mac, so nothing travels over a network.
    pub fn is_local(&self) -> bool {
        self.host == "localhost"
            || self.host.ends_with(".localhost")
            || self.host.parse::<IpAddr>().is_ok_and(|ip| ip.to_canonical().is_loopback() || ip.is_unspecified())
    }

    /// For people. Some services put a token into the path, so parts that look like one are left out.
    pub fn shown(&self) -> String {
        let secret = |p: &&str| {
            p.len() >= 16 && !p.contains('.') && p.bytes().any(|b| b.is_ascii_digit()) && p.bytes().any(|b| b.is_ascii_alphabetic())
        };
        let path: Vec<&str> = self.path.split('/').map(|p| if secret(&p) { "…" } else { p }).collect();
        format!("{}{}", self.server(), path.join("/").trim_end_matches('/'))
    }

    /// The address of a server that has no name.
    pub fn ip(&self) -> Option<IpAddr> {
        self.host.parse().ok()
    }

    /// Host and port as they stand in an address and in the `Host` header of a request.
    pub fn authority(&self) -> String {
        authority(&self.host, self.port, if self.secure { 443 } else { 80 })
    }

    fn server(&self) -> String {
        format!("{}://{}", if self.secure { "https" } else { "http" }, self.authority())
    }
}

/// `host` has no brackets. The port is left out if it is the usual one.
pub fn authority(host: &str, port: u16, usual: u16) -> String {
    let host = if host.contains(':') { format!("[{host}]") } else { host.to_owned() };
    if port == usual { host } else { format!("{host}:{port}") }
}

/// The whole address. Can hold a token in its path, so it is for the service and not for a screen or a log.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.server(), self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses_without_their_logins() {
        let a = |t: &str| Address::parse(t).map(|a| a.to_string());
        assert_eq!(a("https://me:pw@Nexus.Corp.test/repository/npm?x=1#y").unwrap(), "https://nexus.corp.test/repository/npm/");
        assert_eq!(a(" http://10.0.0.5:8081/npm// ").unwrap(), "http://10.0.0.5:8081/npm/");
        assert_eq!(a("HTTPS://jitpack.io").unwrap(), "https://jitpack.io/");
        assert_eq!(a("https://[::1]:443/a").unwrap(), "https://[::1]/a/");
        assert_eq!(a("https://npm.corp.test/@team/x").unwrap(), "https://npm.corp.test/@team/x/");
        for odd in [
            "https://me/p@host.test/a",
            "https://me?p@host.test",
            "https://me#p@host.test/a",
            "https://${host}/a",
            "https://a/${x}",
            "file:///x",
            "git+ssh://a/b",
            "https://",
            "https:///x",
            "https://a:x/",
            "https://a/../b",
            "https://a b/",
            "//a/b",
            "https://a..b/",
            "https://a:0/",
        ] {
            assert_eq!(a(odd), None, "{odd}");
        }
    }

    #[test]
    fn tokens_in_a_path_are_not_shown() {
        let shown = |t: &str| Address::parse(t).unwrap().shown();
        assert_eq!(shown("https://dl.example.com/a1b2c3d4e5f6a7b8c9/team/maven/"), "https://dl.example.com/…/team/maven");
        assert_eq!(shown("https://nexus.example.com/repository/maven-releases"), "https://nexus.example.com/repository/maven-releases");
    }

    #[test]
    fn this_mac_is_not_a_network() {
        for (t, local) in [
            ("http://localhost:4873", true),
            ("http://127.0.0.1/", true),
            ("http://[::1]/", true),
            ("http://localhost.example.com/", false),
            ("http://192.168.1.2/", false),
        ] {
            assert_eq!(Address::parse(t).unwrap().is_local(), local, "{t}");
        }
    }
}

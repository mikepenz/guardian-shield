//! The proxy in the network settings of macOS, which many programs follow.

use super::Proxy;
use crate::{Mac, unclear};
use std::io;

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    let said = mac.ask("/usr/sbin/scutil", &["--proxy"])?;
    if !said.ok || !said.text.starts_with("<dictionary>") {
        return unclear("scutil");
    }
    Ok(parse(&said.text))
}

/// Reads the entries of the outer dictionary, which are the ones of the connection in use. The proxy for plain HTTP is
/// left out, since registries are asked with HTTPS.
fn parse(text: &str) -> Vec<Proxy> {
    let value = |name: &str| {
        text.lines().find_map(|line| {
            let (key, value) = line.strip_prefix("  ")?.split_once(" : ")?;
            (key == name).then_some(value.trim())
        })
    };
    let on = |name: &str| value(name) == Some("1");
    let mut found = Vec::new();
    for (enabled, host, port) in [("HTTPSEnable", "HTTPSProxy", "HTTPSPort"), ("SOCKSEnable", "SOCKSProxy", "SOCKSPort")] {
        let Some(host) = value(host).filter(|_| on(enabled)) else { continue };
        // An address of the newer kind needs brackets before a port.
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
        let address = value(port).map_or(host.clone(), |port| format!("{host}:{port}"));
        found.extend(Proxy::new("macOS", &address));
    }
    if on("ProxyAutoConfigEnable") || on("ProxyAutoDiscoveryEnable") {
        found.push(Proxy::chosen("macOS"));
    }
    found
}

#[cfg(test)]
mod tests {
    use crate::{Mac, Said, State::*, TOOLS, look, testing::Person};
    use std::io;

    macro_rules! says {
        ($body:literal) => {{
            fn ask(program: &str, args: &[&str]) -> io::Result<Said> {
                assert_eq!((program, args), ("/usr/sbin/scutil", &["--proxy"][..]));
                Ok(Said { ok: true, text: concat!("<dictionary> {\n", $body, "\n}").into() })
            }
            let me = Person::with(&[]);
            let found = look(&Mac { ask, ..me.mac() }, TOOLS).into_iter().find(|f| f.id == "tools-proxy").unwrap();
            (found.outcome.state, found.outcome.text)
        }};
    }

    #[test]
    fn reads_the_network_settings() {
        let (state, said) = says!("  HTTPSEnable : 1\n  HTTPSPort : 8080\n  HTTPSProxy : proxy.corp.test");
        assert!(state == Weak && said.contains("proxy.corp.test:8080 (macOS)"), "{said}");
        let (state, said) = says!("  SOCKSEnable : 1\n  SOCKSProxy : ::1\n  SOCKSPort : 1080");
        assert!(state == Unknown && said.contains("[::1]:1080"), "{said}");
        let (state, said) = says!("  ProxyAutoConfigEnable : 1\n  ProxyAutoConfigURLString : http://u:pw@wpad.test/a.pac");
        assert!(state == Weak && said.contains("a file or the network chooses (macOS)") && !said.contains("pw"), "{said}");
        assert_eq!(says!("  ProxyAutoDiscoveryEnable : 1").0, Weak);
        // Off, only for plain HTTP, or of a connection that is not in use.
        assert_eq!(says!("  HTTPSEnable : 0\n  HTTPSProxy : a.test\n  HTTPEnable : 1\n  HTTPProxy : a.test").0, Good);
        assert_eq!(
            says!("  __SCOPED__ : <dictionary> {\n    en0 : <dictionary> {\n      HTTPSEnable : 1\n      HTTPSProxy : a.test\n    }\n  }")
                .0,
            Good
        );
    }
}

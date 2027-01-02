//! Proxies that lead downloads past the checks. The network extension only sees connections to registries, and a tool that
//! uses a proxy connects to that instead.
//!
//! Every tool tells of its own proxies in its module. The shell profiles and macOS have modules here. Only servers are
//! ever named, since an address of a proxy often holds a password.

mod macos;
mod shell;

use super::{cargo, gradle, maven, npm, pip, pnpm, uv, yarn};
use crate::{Check, Mac, Outcome};
use guardian_format::{local, server};
use std::io;

/// A proxy that is set somewhere.
pub struct Proxy {
    /// Where a person finds it.
    by: String,
    way: Way,
}

enum Way {
    /// The address as it is written.
    Address(String),
    /// A file or the network chooses the proxy, so its server is not known here.
    Chosen,
}

impl Proxy {
    /// `None` for the values that mean no proxy.
    pub fn new(by: impl Into<String>, address: &str) -> Option<Self> {
        (!["", "false", "null"].contains(&address)).then(|| Self { by: by.into(), way: Way::Address(address.to_owned()) })
    }

    pub fn chosen(by: impl Into<String>) -> Self {
        Self { by: by.into(), way: Way::Chosen }
    }
}

type Source = fn(&Mac) -> io::Result<Vec<Proxy>>;

/// Everything that can name a proxy.
const SOURCES: [Source; 10] = [
    npm::proxies,
    pnpm::proxies,
    yarn::proxies,
    pip::proxies,
    uv::proxies,
    cargo::proxies,
    maven::proxies,
    gradle::proxies,
    shell::proxies,
    macos::proxies,
];

/// Servers, each with the places that name it.
#[derive(Default)]
struct Servers(Vec<(String, Vec<String>)>);

impl Servers {
    fn add(&mut self, server: &str, by: String) {
        match self.0.iter_mut().find(|(s, _)| s == server) {
            Some((_, places)) if places.contains(&by) => {}
            Some((_, places)) => places.push(by),
            None => self.0.push((server.to_owned(), vec![by])),
        }
    }

    fn list(&self) -> String {
        self.0.iter().map(|(server, by)| format!("{server} ({})", by.join(", "))).collect::<Vec<_>>().join("; ")
    }
}

/// What was found, by how much can be said about it.
#[derive(Default)]
struct Found {
    /// Proxies elsewhere. What goes through them is not seen.
    outside: Servers,
    /// Proxies on this Mac, and addresses that cannot be read.
    unsure: Servers,
}

impl Found {
    fn add(&mut self, proxy: Proxy) {
        match proxy.way {
            Way::Chosen => self.outside.add("one that a file or the network chooses", proxy.by),
            Way::Address(address) => match server(&address) {
                Some(host) if local(host) => self.unsure.add(host, proxy.by),
                Some(host) => self.outside.add(host, proxy.by),
                None => self.unsure.add("a server that cannot be read", proxy.by),
            },
        }
    }
}

pub struct Proxies;

impl Check for Proxies {
    fn id(&self) -> &'static str {
        "tools-proxy"
    }
    fn title(&self) -> &'static str {
        "Proxies"
    }
    fn why(&self) -> &'static str {
        "A tool that uses a proxy asks the proxy for its downloads, not the registry. Guardian Shield watches the connections to registries, so it does not see those."
    }
    fn applies(&self, mac: &Mac) -> bool {
        mac.home.is_some()
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let (mut found, mut failed) = (Found::default(), None);
        for source in SOURCES {
            // What can be read is still told when something else cannot.
            match source(mac) {
                Ok(proxies) => proxies.into_iter().for_each(|p| found.add(p)),
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        if !found.outside.0.is_empty() {
            let mut text =
                format!("Guardian Shield does not check what comes through a proxy elsewhere. Set here: {}.", found.outside.list());
            if !found.unsure.0.is_empty() {
                text += &format!(" Also set: {}.", found.unsure.list());
            }
            return Outcome::weak(
                text,
                "If you do not need the proxy, remove it where it is set. A company network may need it, and what goes through it then stays unchecked.",
            );
        }
        if !found.unsure.0.is_empty() {
            return Outcome::unknown(format!(
                "A proxy is set: {}. It is not verified that Guardian Shield checks what comes through it.",
                found.unsure.list()
            ));
        }
        match failed {
            Some(e) => Err(e),
            None => Outcome::good(
                "No proxy is set in macOS, in your shell profiles or in the settings of your package managers that were read.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mac, Said, State, State::*, TOOLS, look, testing::Person};
    use std::io;

    fn direct(_: &str, _: &[&str]) -> io::Result<Said> {
        Ok(Said { ok: true, text: "<dictionary> {\n}".into() })
    }

    fn found(files: &[(&str, &str)]) -> (State, String) {
        let me = Person::with(files);
        let mac = Mac { ask: direct, ..me.mac() };
        let found = look(&mac, TOOLS).into_iter().find(|f| f.id == "tools-proxy").unwrap();
        assert!(found.changes.is_empty(), "advice only");
        assert_eq!(found.outcome.fix.is_empty(), found.outcome.state != Weak);
        (found.outcome.state, found.outcome.text)
    }

    #[test]
    fn finds_the_proxy_of_every_tool() {
        for (tool, file, text, by) in [
            ("bin/npm", "me/.npmrc", "https-proxy=http://u:pw@proxy.test:8\n", "(npm)"),
            ("bin/npm", "me/.npmrc", "proxy=http://proxy.test:8\n", "(npm)"),
            ("bin/pnpm", "me/Library/Preferences/pnpm/config.yaml", "httpsProxy: http://proxy.test:8\n", "(pnpm)"),
            ("bin/pnpm", "me/.npmrc", "https-proxy=http://proxy.test:8\n", "(pnpm)"),
            ("bin/pnpm", "me/Library/Preferences/pnpm/rc", "https-proxy=http://proxy.test:8\n", "(pnpm)"),
            ("bin/yarn", "me/.yarnrc.yml", "httpsProxy: \"http://proxy.test:8\"\n", "(Yarn)"),
            ("bin/yarn", "me/.yarnrc.yml", "networkSettings:\n  \"*.test\":\n    httpProxy: http://proxy.test:8\n", "(Yarn)"),
            ("bin/yarn", "me/.yarnrc", "https-proxy \"http://proxy.test:8\"\n", "(Yarn)"),
            ("bin/pip3", "me/.config/pip/pip.conf", "[global]\nproxy = u:pw@proxy.test:8\n", "(pip)"),
            ("bin/uv", "me/.config/uv/uv.toml", "https-proxy = \"http://proxy.test:8\"\n", "(uv)"),
            ("bin/cargo", "me/.cargo/config.toml", "[http]\nproxy = \"proxy.test:8\"\n", "(Cargo)"),
            ("bin/mvn", "me/.m2/settings.xml", "<proxies><proxy><host>proxy.test</host><port>8</port></proxy></proxies>", "(Maven)"),
            (
                "bin/gradle",
                "me/.gradle/gradle.properties",
                "systemProp.https.proxyHost=proxy.test\nsystemProp.https.proxyPort=8\n",
                "(Gradle)",
            ),
            ("bin/x", "me/.zshrc", "export HTTPS_PROXY=http://proxy.test:8 # work\n", "(HTTPS_PROXY in ~/.zshrc)"),
            ("bin/x", "me/.profile", "all_proxy='socks5://proxy.test:8'\n", "(all_proxy in ~/.profile)"),
            ("bin/cargo", "me/.gitconfig", "[http]\n\tproxy = http://u:pw@proxy.test:8\n", "(Cargo, from Git’s http.proxy)"),
        ] {
            let (state, said) = found(&[(tool, ""), (file, text)]);
            assert!(
                state == Weak && said.contains("proxy.test:8") && said.contains(by) && !said.contains("pw"),
                "{text}: {state:?} {said}"
            );
        }
    }

    #[test]
    fn what_means_no_proxy_is_none() {
        for (file, text) in [
            ("me/.npmrc", "proxy=false\nhttps-proxy=null\n# proxy=http://a.test\n"),
            ("me/.zshrc", "export HTTPS_PROXY=\n# export ALL_PROXY=http://a.test\nexport NO_PROXY=a.test\n"),
            ("me/.m2/settings.xml", "<proxy><active>false</active><host>a.test</host></proxy>"),
            ("me/.gradle/gradle.properties", "# systemProp.https.proxyHost=a.test\nsystemProp.https.proxyPort=8\n"),
            // Only Cargo reads it for downloads that are checked, and it is not there.
            ("me/.gitconfig", "[http]\n\tproxy = http://a.test\n"),
        ] {
            let (state, said) = found(&[("bin/npm", ""), (file, text)]);
            assert_eq!(state, Good, "{text}: {said}");
        }
    }

    #[test]
    fn a_proxy_on_this_mac_is_not_called_safe() {
        let (state, said) = found(&[("me/.zshrc", "export HTTPS_PROXY=http://127.0.0.1:7890\n")]);
        assert!(state == Unknown && said.contains("127.0.0.1:7890") && said.contains("not verified"), "{said}");
        let both = "export HTTPS_PROXY=http://127.0.0.1:7890\nexport ALL_PROXY=socks5://proxy.test\n";
        let (state, said) = found(&[("me/.zshrc", both)]);
        assert!(state == Weak && said.contains("proxy.test") && said.contains("127.0.0.1:7890"), "{said}");
        let (state, said) = found(&[("me/.zshrc", "export HTTPS_PROXY=$WORK_PROXY\n")]);
        assert!(state == Unknown && said.contains("cannot be read"), "{said}");
    }

    #[test]
    fn the_same_server_is_named_once() {
        let files = [("bin/npm", ""), ("bin/pnpm", ""), ("me/.npmrc", "proxy=http://p.test\nhttps-proxy=http://p.test\n")];
        let (_, said) = found(&files);
        assert!(said.ends_with("Set here: p.test (npm, pnpm)."), "{said}");
    }

    #[test]
    fn a_source_that_cannot_be_read_is_never_good() {
        let me = Person::with(&[]);
        assert_eq!(me.check("tools-proxy").unwrap().0, Unknown, "macOS did not answer");
        let me = Person::with(&[("me/.zshrc", "export HTTPS_PROXY=http://p.test\n")]);
        assert_eq!(me.check("tools-proxy").unwrap().0, Weak, "what was found is still told");
    }
}

//! Go. What `go env -w` wrote, which editors and terminals read alike. A variable of a terminal wins over it.

use crate::{Check, Mac, Outcome};
use guardian_format::{Settings, server};
use std::io;

const FILE: &str = "Library/Application Support/go/env";
/// Where the installer of go.dev puts it, which not every program has in its path.
const INSTALLED: &str = "/usr/local/go/bin/go";
/// The mirror whose downloads we check.
const MIRROR: &str = "proxy.golang.org";

pub struct GoSource;

/// As `go` reads it: `NAME=value`, and a name starts with a capital.
fn settings(mac: &Mac) -> io::Result<Settings> {
    let text = mac.read_home(FILE)?.unwrap_or_default();
    let set = text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase())).filter_map(|l| l.split_once('='));
    Ok(Settings(set.map(|(name, value)| (name.to_owned(), value.trim().to_owned())).filter(|(_, v)| !v.is_empty()).collect()))
}

/// The mirror, or the server on this Mac, which stands for it.
fn checked(source: &str) -> bool {
    server(source).is_some_and(|host| host == MIRROR || (host.starts_with("127.0.0.1:") && source.ends_with("/_go")))
}

/// What a value of `GOPROXY` lets `go` download unchecked, and what to do about it.
fn around(value: &str) -> Vec<(String, &'static str)> {
    const DEFAULT: &str = "Run `go env -u GOPROXY` to return to the default.";
    let mut found = Vec::new();
    let mut rest = value;
    let mut first = true;
    while !rest.is_empty() {
        let at = rest.find([',', '|']).unwrap_or(rest.len());
        let (source, after) = (rest[..at].trim(), rest.get(at..).unwrap_or_default());
        rest = after.get(1..).unwrap_or_default();
        match source {
            "" => continue,
            "off" => break,
            // Behind the mirror it is asked only for what the mirror does not have.
            "direct" if first => found.push(("Go fetches modules straight from their servers (GOPROXY=direct).".into(), DEFAULT)),
            "direct" => break,
            s if checked(s) => {}
            s => {
                let name = server(s).filter(|h| !h.is_empty()).unwrap_or("another source");
                found.push((format!("Go asks {name} for modules, which Guardian Shield does not check (GOPROXY)."), DEFAULT));
            }
        }
        if after.starts_with('|') && !rest.is_empty() {
            let text = "Go asks the next source also when a download is refused (`|` in GOPROXY).";
            found.push((text.into(), "Use commas between the sources of GOPROXY."));
        }
        first = false;
    }
    found.dedup();
    found
}

impl Check for GoSource {
    fn id(&self) -> &'static str {
        "tools-go-source"
    }
    fn title(&self) -> &'static str {
        "Where Go gets modules"
    }
    fn why(&self) -> &'static str {
        "Guardian Shield checks what Go takes from proxy.golang.org. What comes straight from a server or from another proxy is not checked."
    }
    fn applies(&self, mac: &Mac) -> bool {
        mac.program("go").is_some() || mac.has(INSTALLED) || mac.has(FILE)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let all = settings(mac)?;
        let mut found = all.get("GOPROXY").map(around).unwrap_or_default();
        // The second one is what counts when the first is not set.
        let private = ["GONOPROXY", "GOPRIVATE"].into_iter().find_map(|n| Some((n, all.get(n)?))).filter(|(_, v)| *v != "none");
        if let Some((name, _)) = private {
            found.push((
                format!("Go fetches the modules that match {name} straight from their servers."),
                "This is as it should be if only your own modules match.",
            ));
        }
        if all.get("GOSUMDB") == Some("off") {
            found.push((
                "Go does not compare downloads with the public list of checksums (GOSUMDB=off).".into(),
                "Run `go env -u GOSUMDB`.",
            ));
        }
        if found.is_empty() {
            return Outcome::good(match all.get("GOPROXY") {
                Some("off") => "Go downloads no modules (GOPROXY=off).",
                _ => "Go takes modules from a source that Guardian Shield checks.",
            });
        }
        let (texts, fixes): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        let mut fixes: Vec<&str> = fixes;
        fixes.dedup();
        Outcome::weak(texts.join(" "), fixes.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn tells_of_every_way_past_the_check() {
        for (file, state, told) in [
            ("", Good, "checks"),
            ("GOPROXY=https://proxy.golang.org,direct\n", Good, "checks"),
            ("GOPROXY=http://127.0.0.1:31999/_go\n", Good, "checks"),
            ("GOPROXY=off\n", Good, "no modules"),
            ("GOPROXY=off,direct\n", Good, "checks"),
            ("GOPROXY=direct\n", Weak, "GOPROXY=direct"),
            ("GOPROXY=https://proxy.golang.org|direct\n", Weak, "`|`"),
            ("GOPROXY=https://goproxy.acme.test,direct\n", Weak, "goproxy.acme.test"),
            ("GOPROXY=http://127.0.0.1:8080\n", Weak, "127.0.0.1:8080"),
            ("GOPRIVATE=github.com/acme/*\n", Weak, "GOPRIVATE"),
            ("GOPRIVATE=github.com/acme/*\nGONOPROXY=none\n", Good, "checks"),
            ("GONOPROXY=*\n", Weak, "GONOPROXY"),
            ("GOSUMDB=off\n", Weak, "GOSUMDB"),
            ("# GOPROXY=direct\ngoproxy=direct\n", Good, "checks"),
        ] {
            let me = Person::with(&[("bin/go", ""), ("me/Library/Application Support/go/env", file)]);
            let (found, text) = me.check("tools-go-source").unwrap();
            assert!(found == state && text.contains(told), "{file}: {found:?} {text}");
        }
        assert!(Person::with(&[("usr/local/go/bin/go", "")]).check("tools-go-source").is_some());
        assert!(Person::with(&[]).check("tools-go-source").is_none());
    }
}

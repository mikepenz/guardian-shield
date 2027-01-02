//! Cargo. Build scripts always run there, so the wait before new versions is what helps.

use super::{proxy::Proxy, wait};
use crate::{
    Check, Mac, Outcome,
    checks::git,
    early::{Early, Release},
    edit::{Edit, Form},
};
use guardian_format::{Settings, toml};
use std::io;

/// Cargo takes the first of them that is there.
const FILES: [&str; 2] = [".cargo/config", ".cargo/config.toml"];

pub struct CargoAge;

/// A count and a unit, such as `3 days`, or `0`.
fn minutes(value: &str) -> io::Result<f64> {
    let (count, unit) = value.trim().split_once(' ').unwrap_or((value.trim(), ""));
    let factor = match unit.trim().trim_end_matches('s') {
        "second" => Some(1.0 / 60.0),
        "minute" => Some(1.0),
        "hour" => Some(60.0),
        "day" => Some(24.0 * 60.0),
        "week" => Some(7.0 * 24.0 * 60.0),
        "month" => Some(30.0 * 24.0 * 60.0),
        "" if count == "0" => Some(0.0),
        _ => None,
    };
    count
        .parse::<f64>()
        .ok()
        .zip(factor)
        .map(|(c, f)| c * f)
        .ok_or_else(|| io::Error::other("the minimum publish age is not a length of time"))
}

fn settings(mac: &Mac) -> io::Result<Settings> {
    let mut text = None;
    for file in FILES {
        if text.is_none() {
            text = mac.read_home(file)?;
        }
    }
    Ok(toml(&text.unwrap_or_default()))
}

/// Whether there is something of Cargo.
fn there(mac: &Mac) -> bool {
    FILES.iter().any(|f| mac.has(f)) || mac.program("cargo").is_some()
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    if !there(mac) {
        return Ok(Vec::new());
    }
    let proxy = match settings(mac)?.get("http.proxy") {
        Some(address) => Proxy::new("Cargo", address),
        // Without one of its own, Cargo takes the one of Git.
        None => git::setting(mac, "http.proxy")?.and_then(|address| Proxy::new("Cargo, from Git’s http.proxy", &address)),
    };
    Ok(proxy.into_iter().collect())
}

/// The wait in minutes.
fn age(settings: &Settings) -> io::Result<f64> {
    // The one for crates.io alone wins.
    let age = settings.get("registries.crates-io.min-publish-age").or_else(|| settings.get("registry.global-min-publish-age"));
    Ok(age.map(minutes).transpose()?.unwrap_or(0.0))
}

impl Check for CargoAge {
    fn id(&self) -> &'static str {
        "tools-cargo-age"
    }
    fn title(&self) -> &'static str {
        "New versions with Cargo"
    }
    fn why(&self) -> &'static str {
        wait::WHY
    }
    fn applies(&self, mac: &Mac) -> bool {
        there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let settings = settings(mac)?;
        let fix = format!(
            "In ~/.cargo/config.toml, add global-min-publish-age = \"{}\" under [registry]. It needs Cargo 1.100 or newer.",
            wait::days(mac)
        );
        let age = age(&settings)?;
        if age > 0.0 && settings.get("resolver.incompatible-publish-age") == Some("allow") {
            return Outcome::weak(
                "Cargo takes new versions in spite of the minimum age (incompatible-publish-age).",
                "Remove the line incompatible-publish-age = \"allow\" from ~/.cargo/config.toml.",
            );
        }
        wait::judge(mac, "Cargo", age, fix)
    }

    fn early(&self, mac: &Mac, r: &Release) -> io::Result<Option<Early>> {
        let code = format!("CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update {} --precise {}", r.package, r.version);
        let note = "A later cargo update without a name goes back to the older version until the wait is over.";
        Ok((r.ecosystem == "cargo" && age(&settings(mac)?)? > 0.0).then(|| Early::command("Cargo", code, note)))
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        let file = FILES.into_iter().find(|f| mac.has(f)).unwrap_or(FILES[1]);
        vec![
            Edit { file, form: Form::Toml("resolver"), name: "incompatible-publish-age", value: None },
            Edit { file, form: Form::Toml("registry"), name: "global-min-publish-age", value: Some(format!("\"{}\"", wait::days(mac))) },
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_how_long_cargo_waits() {
        let id = "tools-cargo-age";
        for (text, wanted) in [
            ("", Weak),
            ("[registry]\nglobal-min-publish-age = \"7 days\"\n", Good),
            ("registry = { global-min-publish-age = \"1 week\" }\n", Good),
            ("[registry]\nglobal-min-publish-age = \"0\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"2 hours\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"7 days\"\n[resolver]\nincompatible-publish-age = \"allow\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"7 days\"\n[registries.crates-io]\nmin-publish-age = \"0\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"later\"\n", Unknown),
        ] {
            assert_eq!(Person::with(&[("me/.cargo/config.toml", text)]).check(id).unwrap().0, wanted, "{text}");
        }
        let both =
            Person::with(&[("me/.cargo/config", ""), ("me/.cargo/config.toml", "[registry]\nglobal-min-publish-age = \"7 days\"\n")]);
        assert_eq!(both.check(id).unwrap().0, Weak, "Cargo reads the older name first");
    }
}

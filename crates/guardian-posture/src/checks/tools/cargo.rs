//! Cargo. Build scripts always run there, so the wait before new versions is what helps.

use super::wait;
use crate::{Check, Mac, Outcome, edit::{Edit, Form}};
use guardian_format::toml;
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
    count.parse::<f64>().ok().zip(factor).map(|(c, f)| c * f).ok_or_else(|| io::Error::other("the minimum publish age is not a length of time"))
}

impl Check for CargoAge {
    fn id(&self) -> &'static str { "tools-cargo-age" }
    fn title(&self) -> &'static str { "New versions with Cargo" }
    fn why(&self) -> &'static str { "Crates can run code while they are built, and most harmful versions are removed within days." }
    fn applies(&self, mac: &Mac) -> bool { FILES.iter().any(|f| mac.has(f)) || mac.program("cargo").is_some() }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let mut text = None;
        for file in FILES {
            if text.is_none() {
                text = mac.read_home(file)?;
            }
        }
        let settings = toml(&text.unwrap_or_default());
        let fix = "In ~/.cargo/config.toml, add global-min-publish-age = \"3 days\" under [registry]. It needs Cargo 1.100 or newer.";
        // The one for crates.io alone wins.
        let age = settings.get("registries.crates-io.min-publish-age").or_else(|| settings.get("registry.global-min-publish-age"));
        let age = age.map(minutes).transpose()?.unwrap_or(0.0);
        if age > 0.0 && settings.get("resolver.incompatible-publish-age") == Some("allow") {
            return Outcome::weak(
                "Cargo takes new versions in spite of the minimum age (incompatible-publish-age).",
                "Remove the line incompatible-publish-age = \"allow\" from ~/.cargo/config.toml.",
            );
        }
        wait::judge("Cargo", age, fix)
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        let file = FILES.into_iter().find(|f| mac.has(f)).unwrap_or(FILES[1]);
        vec![
            Edit { file, form: Form::Toml("resolver"), name: "incompatible-publish-age", value: None },
            Edit { file, form: Form::Toml("registry"), name: "global-min-publish-age", value: Some("\"3 days\"") },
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
            ("[registry]\nglobal-min-publish-age = \"3 days\"\n", Good),
            ("registry = { global-min-publish-age = \"1 week\" }\n", Good),
            ("[registry]\nglobal-min-publish-age = \"0\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"2 hours\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"3 days\"\n[resolver]\nincompatible-publish-age = \"allow\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"3 days\"\n[registries.crates-io]\nmin-publish-age = \"0\"\n", Weak),
            ("[registry]\nglobal-min-publish-age = \"later\"\n", Unknown),
        ] {
            assert_eq!(Person::with(&[("me/.cargo/config.toml", text)]).check(id).unwrap().0, wanted, "{text}");
        }
        let both = Person::with(&[("me/.cargo/config", ""), ("me/.cargo/config.toml", "[registry]\nglobal-min-publish-age = \"3 days\"\n")]);
        assert_eq!(both.check(id).unwrap().0, Weak, "Cargo reads the older name first");
    }
}

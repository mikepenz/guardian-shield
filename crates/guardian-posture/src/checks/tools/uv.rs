//! uv. The file of the person wins over the one of the Mac.

use super::{proxy::Proxy, wait};
use crate::{Check, Mac, Outcome};
use guardian_format::{Settings, toml};
use std::io;

const USER: &str = ".config/uv/uv.toml";
const SYSTEM: &str = "/etc/uv/uv.toml";

pub struct UvAge;

/// `7 days`, `1 week` or `P7D`, the usual forms. `None` for a date and for rarer ones.
fn minutes(value: &str) -> Option<f64> {
    let short = value.strip_prefix('P').and_then(|v| Some((v.get(..v.len().checked_sub(1)?)?, v.get(v.len() - 1..)?)));
    let (count, unit) = short.or_else(|| value.trim().split_once(' '))?;
    let factor = match unit.trim().trim_end_matches('s') {
        "hour" => 60.0,
        "day" | "D" => 24.0 * 60.0,
        "week" | "W" => 7.0 * 24.0 * 60.0,
        _ => return None,
    };
    Some(f64::from(count.parse::<u32>().ok()?) * factor)
}

fn settings(mac: &Mac) -> io::Result<Settings> {
    let mut all = toml(&mac.read(SYSTEM)?.unwrap_or_default());
    all.0.extend(toml(&mac.read_home(USER)?.unwrap_or_default()).0);
    Ok(all)
}

pub fn proxies(mac: &Mac) -> io::Result<Vec<Proxy>> {
    let settings = settings(mac)?;
    Ok(["http-proxy", "https-proxy"].iter().filter_map(|name| Proxy::new("uv", settings.get(name)?)).collect())
}

/// `None` if uv does not wait, which is how it should be: it writes the limit of a person into every `uv.lock` and refuses
/// those that were made without it. So this is nothing to recommend, and Guardian Shield waits for uv.
fn limit(mac: &Mac) -> io::Result<Option<String>> {
    let all = settings(mac)?;
    Ok(all.get("exclude-newer").filter(|v| !["", "false"].contains(v)).map(str::to_owned))
}

impl Check for UvAge {
    fn id(&self) -> &'static str {
        "tools-uv-age"
    }
    fn title(&self) -> &'static str {
        "New versions with uv"
    }
    fn why(&self) -> &'static str {
        "uv writes this limit into every uv.lock and refuses lockfiles that were made without it, also on other computers. Guardian Shield makes new versions wait without that."
    }
    fn applies(&self, mac: &Mac) -> bool {
        !matches!(limit(mac), Ok(None))
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let after = match limit(mac)?.as_deref().and_then(minutes) {
            Some(m) => format!("only {} after they are published", wait::span(m)),
            None => "only up to a limit".into(),
        };
        Outcome::good(format!("uv takes new versions {after} (exclude-newer). Its lockfiles depend on that setting."))
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn tells_of_a_limit_and_recommends_none() {
        for (system, user, wanted) in [
            ("", "", None),
            ("", "[pip]\nexclude-newer = \"3 days\"\n", None),
            ("exclude-newer = \"P7D\"\n", "exclude-newer = false\n", None),
            ("", "exclude-newer = \"1 week\"\n", Some("only 7 days after")),
            ("exclude-newer = \"P7D\"\n", "", Some("only 7 days after")),
            ("", "exclude-newer = \"2026-12-01T00:00:00Z\"\n", Some("only up to a limit")),
        ] {
            let me = Person::with(&[("bin/uv", ""), ("etc/uv/uv.toml", system), ("me/.config/uv/uv.toml", user)]);
            let found = me.check("tools-uv-age");
            assert_eq!(found.is_some(), wanted.is_some(), "{system}{user}");
            assert!(found.is_none_or(|(state, text)| state == Good && text.contains(wanted.unwrap())), "{system}{user}");
        }
    }
}

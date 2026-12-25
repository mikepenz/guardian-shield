//! uv. The file of the person wins over the one of the Mac.

use crate::{Check, Mac, Outcome, edit::{Edit, Form}};
use guardian_format::toml;
use std::io;

const USER: &str = ".config/uv/uv.toml";
const SYSTEM: &str = "/etc/uv/uv.toml";

pub struct UvAge;

/// From the folder that Homebrew keeps it in, or from what the installer of uv wrote down. `None` for any other.
fn version(mac: &Mac) -> Option<(u32, u32, u32)> {
    let program = mac.program("uv")?;
    let mut parts = program.iter().skip_while(|p| *p != "Cellar").skip(1);
    let text = match (parts.next(), parts.next()) {
        (Some(name), Some(version)) if name == "uv" => version.to_str()?.to_owned(),
        _ => {
            let receipt: serde_json::Value = serde_json::from_str(&mac.read_home(".config/uv/uv-receipt.json").ok()??).ok()?;
            let folder = std::path::Path::new(receipt["install_prefix"].as_str()?);
            // It may speak of another one.
            if !program.starts_with(std::fs::canonicalize(mac.path(folder)).ok()?) {
                return None;
            }
            receipt["version"].as_str()?.to_owned()
        }
    };
    let mut numbers = text.split(['.', '_', '-', '+']).map(|n| n.parse().ok());
    Some((numbers.next()??, numbers.next()??, numbers.next()??))
}

impl Check for UvAge {
    fn id(&self) -> &'static str { "tools-uv-age" }
    fn title(&self) -> &'static str { "New versions with uv" }
    fn why(&self) -> &'static str { "Most harmful versions are removed within days, so waiting keeps them away even if Guardian Shield is off." }
    fn applies(&self, mac: &Mac) -> bool { mac.has(USER) || mac.program("uv").is_some() }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let mut all = toml(&mac.read(SYSTEM)?.unwrap_or_default());
        all.0.extend(toml(&mac.read_home(USER)?.unwrap_or_default()).0);
        match all.get("exclude-newer") {
            None | Some("" | "false") => Outcome::weak(
                "uv installs versions as soon as they are published.",
                "Add the line exclude-newer = \"3 days\" to ~/.config/uv/uv.toml, above the first [section]. It needs uv 0.9.17 or newer.",
            ),
            // A date or a length of time.
            Some(_) => Outcome::good("uv skips packages that are newer than the limit in exclude-newer."),
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        // An older one cannot read the value, and might then leave out the whole file.
        if version(mac).is_none_or(|v| v < (0, 9, 17)) {
            return Vec::new();
        }
        vec![Edit { file: USER, form: Form::Toml(""), name: "exclude-newer", value: Some("\"3 days\"") }]
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_whether_uv_waits() {
        for (system, user, wanted) in [
            ("", "", Weak),
            ("", "exclude-newer = \"3 days\"\n", Good),
            ("", "exclude-newer = \"2026-12-01T00:00:00Z\"\n", Good),
            ("", "[pip]\nexclude-newer = \"3 days\"\n", Weak),
            ("exclude-newer = \"P7D\"\n", "", Good),
            ("exclude-newer = \"P7D\"\n", "exclude-newer = false\n", Weak),
        ] {
            let me = Person::with(&[("etc/uv/uv.toml", system), ("me/.config/uv/uv.toml", user)]);
            assert_eq!(me.check("tools-uv-age").unwrap().0, wanted, "{system}{user}");
        }
    }
}

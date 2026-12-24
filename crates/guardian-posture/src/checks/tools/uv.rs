//! uv. The file of the person wins over the one of the Mac.

use crate::{Check, Mac, Outcome};
use guardian_format::toml;
use std::io;

const USER: &str = ".config/uv/uv.toml";
const SYSTEM: &str = "/etc/uv/uv.toml";

pub struct UvAge;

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

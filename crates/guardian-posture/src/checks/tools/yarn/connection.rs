//! Certificate checks that are turned off for Yarn.

use super::{CLASSIC, FILE, Yarn, classic_setting};
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use std::io;

pub struct YarnConnection;

/// Whether the file of the later versions turns them off. Version 1 does not read it.
fn current(mac: &Mac) -> io::Result<bool> {
    let yarn = Yarn::read(mac)?;
    Ok(yarn.version.is_none_or(|v| v.0 > 1) && yarn.settings.get("enableStrictSsl") == Some("false"))
}

/// The same for the file of version 1, which later ones do not read.
fn classic(mac: &Mac) -> io::Result<bool> {
    let off = mac.read_home(CLASSIC)?.is_some_and(|text| classic_setting(&text, "strict-ssl").as_deref() == Some("false"));
    Ok(Yarn::read(mac)?.version.is_none_or(|v| v.0 == 1) && off)
}

impl Check for YarnConnection {
    fn id(&self) -> &'static str {
        "tools-yarn-connection"
    }
    fn title(&self) -> &'static str {
        "Certificate checks of Yarn"
    }
    fn why(&self) -> &'static str {
        "Without an encrypted and verified connection, someone on the network can swap the packages you download."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Yarn::there(mac) || mac.has(CLASSIC)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        if current(mac)? {
            Outcome::bad(
                "Yarn doesn’t verify certificates (enableStrictSsl).",
                "Remove the line enableStrictSsl: false from ~/.yarnrc.yml.",
            )
        } else if classic(mac)? {
            Outcome::bad("Yarn 1 doesn’t verify certificates (strict-ssl).", "Remove the line strict-ssl false from ~/.yarnrc.")
        } else {
            Outcome::good("No setting of Yarn turns certificate checks off.")
        }
    }

    fn edits(&self, mac: &Mac) -> Vec<Edit> {
        // Only a line that turns them off is taken out.
        [
            (current(mac), Edit { file: FILE, form: Form::Yaml, name: "enableStrictSsl", value: None }),
            (classic(mac), Edit { file: CLASSIC, form: Form::Words, name: "strict-ssl", value: None }),
        ]
        .into_iter()
        .filter_map(|(off, edit)| off.is_ok_and(|off| off).then_some(edit))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{State::*, testing::Person};

    #[test]
    fn finds_certificate_checks_that_are_off() {
        let id = "tools-yarn-connection";
        let package = |version: &str| format!(r#"{{"name": "yarn", "version": "{version}"}}"#);
        for (version, file, text, wanted) in [
            ("4.19.0", "me/.yarnrc.yml", "", Good),
            ("4.19.0", "me/.yarnrc.yml", "enableStrictSsl: false\n", Bad),
            ("4.19.0", "me/.yarnrc.yml", "enableStrictSsl: true\n", Good),
            ("4.19.0", "me/.yarnrc", "strict-ssl false\n", Good),
            ("1.22.22", "me/.yarnrc", "strict-ssl false\n", Bad),
            ("1.22.22", "me/.yarnrc", "\"strict-ssl\" false\n", Bad),
            ("1.22.22", "me/.yarnrc.yml", "enableStrictSsl: false\n", Good),
        ] {
            let package = package(version);
            let me = Person::with(&[
                ("bin/yarn", "->../yarn/bin/yarn.js"),
                ("yarn/bin/yarn.js", ""),
                ("yarn/package.json", &package),
                (file, text),
            ]);
            assert_eq!(me.check(id).unwrap().0, wanted, "{version} {text}");
        }
        let shim = Person::with(&[("bin/yarn", "a shim"), ("me/.yarnrc", "strict-ssl false\n")]);
        assert_eq!(shim.check(id).unwrap().0, Bad);
    }
}

use super::Npm;
use crate::{
    Check, Mac, Outcome,
    edit::{Edit, Form},
};
use guardian_format::unencrypted;
use std::io;

pub struct NpmConnection;

impl Check for NpmConnection {
    fn id(&self) -> &'static str {
        "tools-npm-connection"
    }
    fn title(&self) -> &'static str {
        "Connection of npm"
    }
    fn why(&self) -> &'static str {
        "Without an encrypted and verified connection, someone on the network can swap the packages you download."
    }
    fn applies(&self, mac: &Mac) -> bool {
        Npm::there(mac)
    }

    fn run(&self, mac: &Mac) -> io::Result<Outcome> {
        let settings = Npm::read(mac)?.settings;
        if settings.get("strict-ssl") == Some("false") {
            return Outcome::bad(
                "npm doesn’t verify certificates (strict-ssl).",
                "Remove the line strict-ssl=false from ~/.npmrc or the global npmrc (npm config get globalconfig shows it).",
            );
        }
        // The registry, and those of single scopes. Only the last line of a name counts.
        let registries = settings.0.iter().filter(|(n, _)| n == "registry" || n.ends_with(":registry"));
        match registries.filter_map(|(n, _)| settings.get(n)).find_map(unencrypted) {
            Some(server) => Outcome::bad(
                format!("npm gets packages without encryption from {server}."),
                "Change http:// to https:// in the registry lines of ~/.npmrc or the global npmrc.",
            ),
            None => Outcome::good("npm uses encrypted connections and verifies certificates."),
        }
    }

    fn edits(&self, _: &Mac) -> Vec<Edit> {
        vec![Edit { file: ".npmrc", form: Form::Npmrc, name: "strict-ssl", value: None }]
    }
}

//! GitHub Copilot: the hooks of a repository.

use super::{File, Source, hooks};
use crate::{entry::Entry, json::Json};

pub struct Copilot;

impl Source for Copilot {
    fn id(&self) -> &'static str {
        "copilot"
    }

    fn places(&self) -> &'static [&'static str] {
        &[".github/hooks/*.json", ".github/copilot/settings.json", ".github/copilot/settings.local.json"]
    }

    fn read(&self, file: &File) -> Option<Vec<Entry>> {
        let json = Json::new(file.text);
        let mut entries = Vec::new();
        if let Some(hooks) = json.root()?.get("hooks") {
            hooks::events(self.id(), file, hooks, &mut entries);
        }
        Some(entries)
    }
}

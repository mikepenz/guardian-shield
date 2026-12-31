//! Workflows and actions of GitHub. Another repository is pinned by the full hash of a commit, a container image by its
//! digest. What is in the repository itself needs neither.

use super::Rule;
use guardian_github::workflows::read_workflow;
use guardian_registry::{Open, pins::is_commit};

pub struct Actions;

pub fn is_workflow(path: &str) -> bool {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    (name.ends_with(".yml") || name.ends_with(".yaml"))
        && (matches!(name, "action.yml" | "action.yaml") || folder == ".github/workflows" || folder.ends_with("/.github/workflows"))
}

impl Rule for Actions {
    fn kind(&self) -> &'static str {
        "unpinned action"
    }
    fn reads(&self, path: &str) -> bool {
        is_workflow(path)
    }
    fn open(&self, _path: &str, text: &str) -> Vec<Open> {
        let seen = read_workflow(text);
        let actions = seen.uses.into_iter().filter(|u| !is_commit(&u.reference)).map(|u| Open::new(u.line, u.action, u.reference));
        let images = seen.images.into_iter().filter_map(|(line, image)| {
            let digest = image.split_once("@sha256:").is_some_and(|(_, d)| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()));
            (!digest).then(|| Open::new(line, "docker image", image))
        });
        actions.chain(images).collect()
    }
}

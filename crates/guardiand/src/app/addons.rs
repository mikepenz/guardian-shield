//! What the app says about the extensions and plugins of editors. For their ecosystems the "project" of an import is the
//! name of an editor, and the names and versions come from files that the extensions wrote about themselves.

use guardian_proxy::Error;
use guardian_registry::{ALL, Ecosystem};

/// The longest name of an editor or an extension.
const LONGEST: usize = 200;

fn plain(text: &str) -> bool {
    !text.is_empty() && text.len() <= LONGEST && !text.chars().any(char::is_control)
}

/// What is taken of an import. For other ecosystems all of it, as it is.
pub fn accepted(eco: &dyn Ecosystem, project: &str, pins: Vec<(String, String)>) -> Result<Vec<(String, String)>, Error> {
    if eco.add_on().is_none() {
        return Ok(pins);
    }
    // A name, so that it is never taken for a folder.
    if !plain(project) || project.contains('/') {
        return Err("this is not the name of an editor".into());
    }
    let pins = pins.into_iter().filter(|(package, version)| plain(package) && eco.is_version(version));
    Ok(pins.map(|(package, version)| (eco.normalize(&package), version)).collect())
}

/// The ecosystems whose "projects" are editors, as a JSON list for a query.
pub fn ids() -> String {
    let ids: Vec<_> = ALL.iter().filter(|e| e.add_on().is_some()).map(|e| e.id()).collect();
    serde_json::json!(ids).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::by_id;

    #[test]
    fn takes_only_names_and_versions_that_can_be_ones() {
        let pins = |all: &[(&str, &str)]| all.iter().map(|(p, v)| ((*p).to_owned(), (*v).to_owned())).collect::<Vec<_>>();
        let (code, npm) = (by_id("vscode").unwrap(), by_id("npm").unwrap());
        let long = "a".repeat(201);
        let all = pins(&[("Pub.Name", "1.0.0"), ("pub.bad\n", "1.0.0"), (&long, "1.0.0"), ("pub.odd", "1 0"), ("", "1.0.0")]);
        assert_eq!(accepted(code, "Visual Studio Code", all.clone()).unwrap(), pins(&[("pub.name", "1.0.0")]));
        assert_eq!(accepted(npm, "/a", all.clone()).unwrap(), all, "lockfiles are taken as they are");
        for project in ["", "/Users/a/code", "a\nb", &long] {
            assert!(accepted(code, project, vec![]).is_err(), "{project:?}");
        }
        assert!(ids().contains("jetbrains") && !ids().contains("npm"));
    }
}

//! What the app says about the extensions and plugins of editors. For their ecosystems the "project" of an import is the
//! name of an editor, and the names and versions come from files that the extensions wrote about themselves.

use super::report;
use guardian_core::{Store, advisory::problems};
use guardian_proxy::{Error, sync::loaded};
use guardian_registry::{ALL, AddOn, Ecosystem, by_id};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};

/// The longest name of an editor or an extension.
const LONGEST: usize = 200;
/// How many a single question may name.
const MOST: usize = 500;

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

/// What one of them is called and how it is removed, as the app is told. `None` for packages.
pub fn kind(eco: &dyn Ecosystem) -> Option<Value> {
    eco.add_on().map(|a| json!({ "noun": a.noun, "remove": a.remove }))
}

/// What the "project" with these ecosystems holds, if it is an editor.
pub fn of(ecosystems: &[String]) -> Option<&'static str> {
    let mut nouns = ecosystems.iter().map(|e| by_id(e).and_then(|e| e.add_on()).map(|a| a.noun));
    let first = nouns.next()??;
    nouns.all(|n| n.is_some()).then_some(first)
}

/// How many an editor has. One whose gallery cannot be told is stored for each, and counts once.
pub fn count(store: &Store, editor: &str) -> Result<i64, Error> {
    let sql = "SELECT COUNT(*) FROM (SELECT DISTINCT package, version FROM used WHERE project = ? AND gone = 0)";
    Ok(store.query(sql, [editor], |r| r.get(0))?.pop().unwrap_or(0))
}

/// One line on why something is reported.
fn why(eco: &dyn Ecosystem, report: &Value) -> String {
    match report["summary"].as_str().filter(|s| !s.is_empty()) {
        Some(summary) => summary.to_owned(),
        None if report["malware"] == true => format!("It is listed as malware for {}.", eco.name()),
        None => format!("A problem is known ({}).", report["id"].as_str().unwrap_or_default()),
    }
}

/// The reports about one version, the most urgent first.
fn reports(store: &Store, eco: &dyn Ecosystem, package: &str, version: &str) -> Result<Vec<Value>, Error> {
    let all = store.advisories(eco, package)?;
    let exploited = store.exploited()?;
    let mut found = problems(eco, &all, version);
    found.sort_by_key(|p| std::cmp::Reverse((p.malware(), p.severity())));
    Ok(found.iter().map(|p| report(eco, p, None, &exploited)).collect())
}

/// Adds to each alert about an extension what a notification has to say: where it is, why, and how it is removed.
pub fn describe(store: &Store, alerts: &mut [Value]) -> Result<(), Error> {
    for alert in alerts {
        let text = |key: &str| alert[key].as_str().unwrap_or_default().to_owned();
        let (package, version, advisory) = (text("package"), text("version"), text("advisory"));
        let Some(eco) = by_id(&text("ecosystem")) else { continue };
        let Some(add_on) = eco.add_on() else { continue };
        let editors = store.query(
            "SELECT DISTINCT project FROM used WHERE eco=?1 AND package=?2 AND version=?3 AND gone = 0 AND project != '' ORDER BY 1",
            (eco.id(), &package, &version),
            |r| r.get::<_, String>(0),
        )?;
        let all = reports(store, eco, &package, &version)?;
        let told = all.iter().find(|r| r["id"] == advisory.as_str()).or_else(|| all.first());
        alert["why"] = told.map(|r| why(eco, r)).unwrap_or_default().into();
        alert["editors"] = editors.into();
        alert["noun"] = add_on.noun.into();
        alert["remove"] = add_on.remove.into();
    }
    Ok(())
}

/// Why something that an editor has is a problem, or that nothing is known, for a person or an agent who asks.
pub fn explain(store: &Store, eco: &dyn Ecosystem, add_on: &AddOn, package: &str, version: &str) -> Result<String, Error> {
    let outside = format!(
        "Editors and IDEs download {}s on their own, so nothing of them passes through Guardian Shield and nothing is blocked.",
        add_on.noun
    );
    let found = reports(store, eco, package, version)?;
    Ok(match found.first() {
        Some(r) => {
            let verdict = if r["malware"] == true { "is listed as malware" } else { "has a warning" };
            format!(
                "{package} {version} {verdict}. {} {outside} {} Tell the person. Do not remove it without asking.",
                why(eco, r),
                add_on.remove
            )
        }
        None if loaded(store, eco) => format!("{outside} Nothing is known against this version in the lists that were read."),
        None => format!("{outside} The lists about {} were not downloaded yet, so nothing can be said about this version.", eco.name()),
    })
}

/// One extension or plugin that is asked about.
#[derive(Deserialize)]
pub struct Wanted {
    ecosystem: String,
    package: String,
    version: String,
}

/// What is known about what `guardian extensions` found, and which ecosystems there is not everything for yet.
pub fn asked_about(store: &Store, wanted: &[Wanted], now: i64) -> Result<Value, Error> {
    if wanted.len() > MOST {
        return Err("too many at once".into());
    }
    let (mut found, mut asked, mut malware) = (Vec::new(), BTreeSet::new(), false);
    let mut seen = HashSet::new();
    for w in wanted {
        let Some(eco) = by_id(&w.ecosystem).filter(|e| e.add_on().is_some()) else { return Err("unknown ecosystem".into()) };
        asked.insert(eco.id());
        let package = eco.normalize(&w.package);
        if !plain(&package) || !eco.is_version(&w.version) || !seen.insert((eco.id(), package.clone(), &w.version)) {
            continue;
        }
        for mut r in reports(store, eco, &package, &w.version)? {
            malware |= r["malware"] == true;
            r["why"] = why(eco, &r).into();
            r["ecosystem"] = eco.id().into();
            r["package"] = w.package.clone().into();
            r["version"] = w.version.clone().into();
            found.push(r);
        }
    }
    let missing: Vec<_> = asked.iter().filter_map(|id| by_id(id)).filter(|e| !loaded(store, *e)).map(|e| e.name()).collect();
    Ok(json!({ "found": found, "not_loaded": missing, "revoke_warning": super::revoke::warning(store, malware, now)? }))
}

/// The ecosystems whose "projects" are editors, as a JSON list for a query.
pub fn ids() -> String {
    let ids: Vec<_> = ALL.iter().filter(|e| e.add_on().is_some()).map(|e| e.id()).collect();
    serde_json::json!(ids).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn says_where_an_extension_is_and_why_it_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let record = br#"{"id":"MAL-1","affected":[{"package":{"ecosystem":"VSCode","name":"Pub.Bad"},"versions":["1.0.0"]}]}"#;
        store.update_advisories(&[guardian_core::advisory::parse(record).unwrap()]).unwrap();
        let run = |c: Value| crate::app::answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        for editor in ["Visual Studio Code", "Visual Studio Code - Insiders"] {
            run(json!({ "command": "import", "ecosystem": "vscode", "project": editor, "at": 5, "pins": [["pub.bad", "1.0.0"]] }));
        }
        run(json!({ "command": "imported" }));

        let alerts = &run(json!({ "command": "notices", "since": 0 }))["alerts"];
        assert_eq!(alerts[0]["editors"], json!(["Visual Studio Code", "Visual Studio Code - Insiders"]));
        assert_eq!((&alerts[0]["noun"], &alerts[0]["why"]), (&json!("extension"), &json!("It is listed as malware for VS Code.")));

        let details = run(json!({ "command": "details", "ecosystem": "vscode", "package": "Pub.Bad", "version": "1.0.0" }));
        assert_eq!((&details["outside"], &details["add_on"]["noun"]), (&json!(true), &json!("extension")));
        let project = &run(json!({ "command": "projects" }))["projects"][0];
        assert_eq!((&project["add_on"], &project["gone"]), (&json!("extension"), &json!(false)));
        // Installed from a file, it is stored for both galleries.
        run(json!({ "command": "import", "ecosystem": "openvsx", "project": project["path"], "at": 5, "pins": [["pub.bad", "1.0.0"]] }));
        assert_eq!(run(json!({ "command": "projects" }))["projects"][0]["packages"], 1);

        let text = crate::app::explain(&store, "vscode", "pub.bad", "1.0.0").unwrap()["explanation"].clone();
        assert!(text.as_str().unwrap().contains("is listed as malware"), "{text}");
        let text = crate::app::explain(&store, "vscode", "pub.fine", "1.0.0").unwrap()["explanation"].clone();
        assert!(text.as_str().unwrap().contains("not downloaded yet"), "no list was read: {text}");

        let asked = [("vscode", "Pub.Bad", "1.0.0"), ("vscode", "Pub.Bad", "2.0.0"), ("openvsx", "pub.bad", "1.0.0")];
        let packages: Vec<_> = asked.map(|(e, p, v)| Wanted { ecosystem: e.into(), package: p.into(), version: v.into() }).into();
        let answer = asked_about(&store, &packages, 10).unwrap();
        let found = answer["found"].as_array().unwrap();
        assert_eq!((found.len(), &found[0]["package"], &found[0]["malware"]), (1, &json!("Pub.Bad"), &json!(true)));
        assert_eq!(answer["not_loaded"], json!(["Open VSX", "VS Code"]));
        assert!(answer["revoke_warning"].is_string());
        let npm = [Wanted { ecosystem: "npm".into(), package: "a".into(), version: "1".into() }];
        assert!(asked_about(&store, &npm, 10).is_err(), "only for extensions and plugins");
    }
}

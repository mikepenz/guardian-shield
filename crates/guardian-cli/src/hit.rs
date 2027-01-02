//! `guardian hit`: looks whether what turned out to be malware is still on this Mac. It runs as the person, only reads,
//! and changes nothing. It prints where things are, never a secret and no list of secrets.

use guardian_sweep::{Answer, Known, Level, Places, Report};
use serde_json::{Value, json};
use std::{error::Error, path::PathBuf, sync::atomic::AtomicBool};

const NOTHING: &str = "No known traces found. This does not show that your Mac is clean.";
const ACT: &str = "If you believe you ran something bad, act as if you were hit.";

pub fn run(named: &[String], as_json: bool) -> Result<(), Box<dyn Error>> {
    let home = std::env::home_dir().ok_or("no home folder")?;
    let named = named.iter().map(|f| std::fs::canonicalize(f).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, _>>()?;
    let history = crate::ask(&json!({ "command": "vulnerabilities" }));
    let known = history.as_ref().map(guardian_sweep::known).unwrap_or_default();
    let places = Places::of(&home);
    let report = look(&places, folders(&places, named, &known), &known, &crate::ask);
    let warning = history.as_ref().ok().and_then(|h| h["revoke_warning"].as_str()).map(str::to_owned);
    let Looked { report, warning: now, problem } = report;
    let warning = now.or(warning);
    if as_json {
        let mut all = serde_json::to_value(&report)?;
        all["revoke_warning"] = json!(warning);
        all["problem"] = json!(problem);
        println!("{all}");
    } else {
        lines(&report, warning.as_deref(), problem.as_deref()).iter().for_each(|l| println!("{l}"));
    }
    Ok(())
}

/// The usual folders with code, those that the history names for a hit, and the ones the person named.
fn folders(places: &Places, named: Vec<PathBuf>, known: &[Known]) -> Vec<PathBuf> {
    let mut all = guardian_import::usual_folders(&places.home);
    all.extend(known.iter().flat_map(|k| &k.projects).map(PathBuf::from).filter(|p| p.is_absolute() && *p != places.home));
    all.extend(named);
    all
}

/// How the service is asked.
type Ask = dyn Fn(&Value) -> Result<Value, Box<dyn Error>>;

struct Looked {
    report: Report,
    /// What to know before revoking a token.
    warning: Option<String>,
    /// Why nothing could be compared.
    problem: Option<String>,
}

fn look(places: &Places, folders: Vec<PathBuf>, known: &[Known], ask: &Ask) -> Looked {
    let found = guardian_sweep::collect(places, &folders, &AtomicBool::new(false));
    let answer: Result<Answer, _> = guardian_sweep::match_pins(&found.pins(), ask);
    let warning = answer.as_ref().ok().and_then(|a| a.revoke_warning.clone());
    let problem = answer.as_ref().err().map(ToString::to_string);
    Looked { report: found.judge(answer.ok().as_ref(), known, crate::now()), warning, problem }
}

fn lines(report: &Report, warning: Option<&str>, problem: Option<&str>) -> Vec<String> {
    let mut all = Vec::new();
    // Before anything else, as it says what to know before acting.
    if let Some(warning) = warning {
        all.push(format!("WARNING: malware was found. {warning}\n"));
    }
    for hit in &report.hits {
        let level = match hit.level {
            Level::Installed => "Installed",
            Level::Cached => "Cached",
            Level::Listed => "Listed",
        };
        let pin = &hit.pin;
        all.push(format!("{level:10}{} {} {} ({})", pin.ecosystem, pin.package, pin.version, hit.advisory));
        for copy in &hit.copies {
            all.push(format!("          {}{}", copy.path, if copy.cached { "  (cache)" } else { "" }));
            all.extend(copy.also.iter().map(|f| format!("          {f}  (stays when the package is removed)")));
        }
        all.extend(hit.listed_in.iter().map(|p| format!("          named by {p}")));
        if hit.level == Level::Listed {
            all.push("          No copy was found. It may have run when it was installed.".into());
        }
    }
    if !report.hits.is_empty() {
        all.push("\nNothing was changed. Open Guardian Shield for what to do. A match is by name and version: a private package of yours can share both.".into());
    }
    let c = &report.checked;
    if !report.matched {
        let why = problem.unwrap_or("the background service did not answer");
        all.push(format!("The copies on this Mac could not be compared with the advisories: {why}"));
        all.push(format!("This says nothing about whether you were hit. Try again. {ACT}"));
        return all;
    }
    if report.hits.is_empty() {
        all.push(NOTHING.into());
    }
    let against = c.records.map_or_else(|| "the".into(), |n| format!("{n}"));
    let old = c.data_from.map(|at| format!(", fetched {}", crate::when(at))).unwrap_or_default();
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    all.push(format!(
        "\nChecked {}: {} with {}, {} and {} cached, against {against} malware records{old}.",
        crate::when(report.at),
        count(c.folders.len(), "folder"),
        count(c.projects, "project"),
        count(c.installed, "installed package"),
        c.cached
    ));
    if c.folders.is_empty() {
        all.push("No project folder was found. Name yours: guardian hit ~/where/your/code/is".into());
    }
    all.push("Not checked:".into());
    all.extend(report.not_checked.iter().map(|n| format!("  - {n}")));
    if report.hits.is_empty() {
        all.push(ACT.into());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, Places) {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let package = home.join("Projects/app/node_modules/bad");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("package.json"), r#"{"name":"bad","version":"1.0.0"}"#).unwrap();
        let places = Places { home, system: dir.path().join("system") };
        (dir, places)
    }

    fn printed(places: &Places, ask: &Ask) -> String {
        let Looked { report, warning, problem } = look(places, folders(places, Vec::new(), &[]), &[], ask);
        lines(&report, warning.as_deref(), problem.as_deref()).join("\n")
    }

    #[test]
    fn a_hit_starts_with_the_warning_and_forbids_nothing() {
        let (_dir, places) = fixture();
        let all = printed(&places, &|q| {
            Ok(match q["pins"].as_array().unwrap().is_empty() {
                true => json!({ "malware": [], "records": 5 }),
                false => {
                    json!({ "malware": [{ "ecosystem": "npm", "package": "bad", "version": "1.0.0", "advisory": "MAL-1" }], "revoke_warning": "Revoke them." })
                }
            })
        });
        assert!(all.starts_with("WARNING: malware was found. Revoke them."), "{all}");
        assert!(all.contains("Installed npm bad 1.0.0 (MAL-1)") && all.contains("node_modules/bad") && !all.contains(NOTHING), "{all}");
    }

    #[test]
    fn nothing_found_is_not_called_clean() {
        let (_dir, places) = fixture();
        let all = printed(&places, &|_| Ok(json!({ "malware": [], "records": 5 })));
        assert!(all.contains(NOTHING) && all.contains("Not checked:") && all.contains(ACT), "{all}");
        assert!(all.contains("1 installed package and") && all.contains("5 malware records") && !all.contains("WARNING"), "{all}");
    }

    #[test]
    fn without_the_service_nothing_is_claimed() {
        let (_dir, places) = fixture();
        let all = printed(&places, &|_| Err("Guardian Shield is not running.".into()));
        assert!(all.contains("could not be compared") && all.contains("not running") && !all.contains(NOTHING), "{all}");
    }
}

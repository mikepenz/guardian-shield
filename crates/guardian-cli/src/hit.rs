//! `guardian hit`: looks whether what turned out to be malware is still on this Mac. It runs as the person, only reads,
//! and changes nothing. It prints where things are, never a secret and no list of secrets.

use guardian_sweep::{Answer, Known, Level, Places, REVOKE_WARNING, Report, Trace};
use serde_json::{Value, json};
use std::{error::Error, path::PathBuf, sync::atomic::AtomicBool};

const NOTHING: &str = "No known traces found. This does not show that your Mac is clean.";
const ACT: &str = "If you believe you ran something bad, act as if you were hit.";
const ERASE: &str = "Someone may have been able to run anything on this Mac. Replace secrets from another device, and consider erasing the Mac and installing macOS again.";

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
    let sure = report.traces.iter().any(|t| t.sure);
    // Before anything else, as it says what to know before acting. A trace is reason enough, also without the service.
    if let Some(warning) = warning.or((!report.traces.is_empty()).then_some(REVOKE_WARNING)) {
        let found = match sure || !report.hits.is_empty() || report.traces.is_empty() {
            true => "malware was found",
            false => "something has a name that malware uses",
        };
        all.push(format!("WARNING: {found}. {warning}\n"));
    }
    if report.traces.iter().any(|t| t.sure && t.remote_access && !t.in_project) {
        all.push(format!("{ERASE}\n"));
    }
    traces(&report.traces, &mut all);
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
    let found = !report.hits.is_empty() || !report.traces.is_empty();
    if found {
        all.push("\nNothing was changed. Open Guardian Shield for what to do. A match is by name and version: a private package of yours can share both.".into());
    }
    let c = &report.checked;
    if !report.matched {
        let why = problem.unwrap_or("the background service did not answer");
        all.push(format!("The copies on this Mac could not be compared with the advisories: {why}"));
        all.push(format!("This says nothing about whether you were hit. Try again. {ACT}"));
        return all;
    }
    if !found {
        all.push(NOTHING.into());
    }
    let against = c.records.map_or_else(|| "the".into(), |n| format!("{n}"));
    let old = c.data_from.map(|at| format!(", fetched {}", crate::when(at))).unwrap_or_default();
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    all.push(format!(
        "\nChecked {}: {} with {}, {} and {} cached, against {against} malware records{old}, and for {} known startup items, files and processes.",
        crate::when(report.at),
        count(c.folders.len(), "folder"),
        count(c.projects, "project"),
        count(c.installed, "installed package"),
        c.cached,
        c.known_traces
    ));
    if c.folders.is_empty() {
        all.push("No project folder was found. Name yours: guardian hit ~/where/your/code/is".into());
    }
    all.push("Not checked:".into());
    all.extend(report.not_checked.iter().map(|n| format!("  - {n}")));
    if !found {
        all.push(ACT.into());
    }
    all
}

/// Each malware once, with what was found of it.
fn traces(traces: &[Trace], all: &mut Vec<String>) {
    let mut told = Vec::new();
    for first in traces {
        if told.contains(&first.id) {
            continue;
        }
        told.push(first.id);
        all.push(format!("Trace     {} (seen {})", first.name, first.seen));
        for t in traces.iter().filter(|t| t.id == first.id) {
            let how = match (t.sure, t.in_project) {
                (false, _) => "  (only the name fits, which can be a legitimate one)",
                (true, true) => "  (in a project: it can have come with the repository without running here)",
                (true, false) => "",
            };
            all.push(format!("          {}: {}{how}", t.what, guardian_sweep::shown(&t.place)));
        }
        all.push(format!("          Takes: {}.", first.steals));
    }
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
        let places = Places { home, system: dir.path().join("system"), processes: Vec::new() };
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
    fn a_trace_is_told_with_the_warning_also_without_the_service() {
        let (_dir, places) = fixture();
        fs::create_dir_all(places.home.join(".dev-env")).unwrap();
        fs::create_dir_all(places.home.join("Library/LaunchAgents")).unwrap();
        let named = printed(&places, &|_| Err("Guardian Shield is not running.".into()));
        assert!(named.starts_with("WARNING: something has a name that malware uses."), "{named}");
        assert!(named.contains("only the name fits") && named.contains("Nothing was changed") && !named.contains(ERASE), "{named}");
        let label = "<key>Label</key><string>com.user.gh-token-monitor</string>";
        fs::write(places.home.join("Library/LaunchAgents/x.plist"), label).unwrap();
        let all = printed(&places, &|_| Ok(json!({ "malware": [], "records": 5 })));
        assert!(all.starts_with("WARNING: malware was found. Revoke tokens") && !all.contains(NOTHING), "{all}");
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

//! "Am I hit?": runs the read-only check as the person and tells what they can do about it. Nothing on the Mac is changed.
//! All that stays with the service is that malware may be here, with the names of what said so.

use crate::{import, project_folders, service};
use guardian_sweep::{Places, Report};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use tauri::{AppHandle, Manager};

type Ask = dyn Fn(&Value) -> Result<Value, String>;

/// Only when a person asks for it. `ran`: treat it as a hit also if nothing is found. `said`: the person ran something.
#[tauri::command]
pub async fn am_i_hit(app: AppHandle, ran: bool, said: bool) -> Result<Value, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let mut folders = import::folders(&app);
    folders.extend(project_folders().await);
    let history = service::control(json!({ "command": "vulnerabilities" })).await;
    let check = move || check(&Places::of(&home), folders, history, ran, said, &|q| service::ask_now(q));
    let (answer, causes) = tauri::async_runtime::spawn_blocking(check).await.map_err(|e| e.to_string())?;
    if !causes.is_empty() {
        // Without the service the report is still worth showing.
        let _ = service::ask(json!({ "command": "open-incident", "causes": causes })).await;
    }
    Ok(answer)
}

/// What code that ran could have reached, with how to replace each. Like the list of secrets, only for the window and
/// only when a person asks: neither the service nor agents get it, as it says where to look.
#[tauri::command]
pub async fn within_reach() -> Result<Value, String> {
    let folders = project_folders().await;
    let home = crate::home()?;
    let list = move || guardian_secrets::within_reach(&home, Path::new("/"), &folders);
    let reach = tauri::async_runtime::spawn_blocking(list).await.map_err(|e| e.to_string())?;
    serde_json::to_value(reach).map_err(|e| e.to_string())
}

/// What the window gets, and what is worth noting as a reason for an incident.
fn check(
    places: &Places,
    mut folders: Vec<PathBuf>,
    history: Result<Value, String>,
    ran: bool,
    said: bool,
    ask: &Ask,
) -> (Value, Vec<Value>) {
    let known = history.as_ref().map(guardian_sweep::known).unwrap_or_default();
    folders.extend(known.iter().flat_map(|k| &k.projects).map(PathBuf::from).filter(|p| p.is_absolute() && *p != places.home));
    let found = guardian_sweep::collect(places, &folders, &AtomicBool::new(false));
    let answer = guardian_sweep::match_pins(&found.pins(), ask);
    let problem = answer.as_ref().err().cloned();
    let report = found.judge(answer.as_ref().ok(), &known, now());
    let warning = answer.ok().and_then(|a| a.revoke_warning).or_else(|| history.ok()?["revoke_warning"].as_str().map(str::to_owned));
    // A trace is reason enough to say it, also without the service.
    let warning = warning.or_else(|| (said || !report.traces.is_empty()).then(|| guardian_sweep::REVOKE_WARNING.to_owned()));
    let steps = guardian_sweep::steps(&report, ran, said);
    let causes = causes(&report, said);
    (json!({ "report": report, "steps": steps, "warning": warning, "problem": problem }), causes)
}

/// Only what is here: a copy or a trace that is more than a name. What only a lockfile or the history names has opened
/// an incident when it was found to be malware, and would open one again after every check.
fn causes(report: &Report, said: bool) -> Vec<Value> {
    let packages = report.hits.iter().filter(|h| !h.copies.is_empty()).map(|h| {
        json!({ "kind": "package", "ecosystem": h.pin.ecosystem, "package": h.pin.package, "version": h.pin.version, "advisory": h.advisory })
    });
    let traces = report.traces.iter().filter(|t| t.sure && !t.in_project).map(|t| json!({ "kind": "trace", "trace": t.id }));
    let said = said.then(|| json!({ "kind": "said" }));
    let mut all: Vec<Value> = packages.chain(traces).chain(said).collect();
    all.dedup();
    all
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_what_is_here_opens_an_incident() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let write = |path: &str, body: &str| {
            let path = home.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        };
        write("code/app/node_modules/bad/package.json", r#"{"name":"bad","version":"1.0.0"}"#);
        write(".local/share/kitty/cat.py", "");
        let places = Places { home: home.clone(), system: dir.path().join("system"), processes: Vec::new() };
        let history = json!({ "vulnerabilities": [
            { "ecosystem": "npm", "package": "gone", "version": "1.0.0", "advisory": "MAL-2", "malware": true, "projects": ["/no/such"] },
        ] });
        let ask = |q: &Value| {
            let some = !q["pins"].as_array().unwrap().is_empty();
            let bad = json!({ "ecosystem": "npm", "package": "bad", "version": "1.0.0", "advisory": "MAL-1" });
            Ok::<_, String>(json!({ "malware": if some { vec![bad] } else { vec![] }, "records": 5 }))
        };
        let (answer, causes) = check(&places, vec![home.join("code")], Ok(history), false, false, &ask);
        assert_eq!(answer["report"]["hits"].as_array().unwrap().len(), 2, "{answer}");
        assert_eq!(
            causes,
            [json!({ "kind": "package", "ecosystem": "npm", "package": "bad", "version": "1.0.0", "advisory": "MAL-1" })],
            "neither what only the history names nor a name alone"
        );
        assert!(answer["warning"].as_str().is_some() && answer["steps"].as_array().is_some_and(|s| !s.is_empty()));

        let down = |_: &Value| Err::<Value, _>("not-running".to_owned());
        let (answer, causes) = check(&places, Vec::new(), Err("not-running".into()), true, true, &down);
        assert_eq!((answer["problem"].as_str(), answer["report"]["matched"].as_bool()), (Some("not-running"), Some(false)));
        assert_eq!(causes, [json!({ "kind": "said" })]);
        assert!(answer["warning"].as_str().is_some_and(|w| w.starts_with("Revoke tokens")));
    }
}

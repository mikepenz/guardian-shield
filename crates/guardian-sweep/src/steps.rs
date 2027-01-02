//! What a person can do about a report, in the safe order, with the commands to do it by hand. Nothing here runs: the
//! commands are text. No step locks another, and none deletes: files are moved to a folder in the home folder.

use crate::{REVOKE_WARNING, Report, Trace};
use serde::Serialize;

/// Where the commands move what was found.
const REMOVED: &str = "\"$HOME/guardian-hit-removed\"";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub id: &'static str,
    pub title: &'static str,
    pub text: &'static str,
    /// To run by hand, in this order.
    pub commands: Vec<String>,
}

fn step(id: &'static str, title: &'static str, text: &'static str, commands: Vec<String>) -> Step {
    Step { id, title, text, commands }
}

/// `ran` says that this is to be treated as a hit also where nothing was found: the person said so, or it was noted
/// before. `said` that the person says they ran something, which could have done anything.
pub fn steps(report: &Report, ran: bool, said: bool) -> Vec<Step> {
    if !ran && !said && report.hits.is_empty() && report.traces.is_empty() {
        return Vec::new();
    }
    let mut all = vec![
        step("know", "Know this before you act", REVOKE_WARNING, Vec::new()),
        step(
            "disconnect",
            "Disconnect from the network",
            "Turn off Wi-Fi and pull the cable, if you can. Nothing more leaves this Mac, and a program that watches a token hears nothing back while you remove it. The steps up to replacing secrets work offline.",
            Vec::new(),
        ),
        step(
            "quit",
            "Quit editors, coding agents and terminals",
            "Their extensions and hooks can start the malware again. For the commands below, open one Terminal window and stay out of project folders.",
            Vec::new(),
        ),
    ];
    let stop = stop(&report.traces);
    if !stop.is_empty() {
        all.push(step(
            "stop",
            "Stop what is running",
            "The startup item is disabled first, so that it is not started again. A process is frozen before it is ended, so that it cannot react. Look at a process before you stop it.",
            stop,
        ));
    }
    let moves = moves(report);
    if !moves.is_empty() {
        all.push(step(
            "move",
            "Move out what was found",
            "Move, don’t delete, so that you can look at it later or put it back. A match by name and version can be a private package of yours: leave what is yours. Do not run a package manager to clean up, as running a tool in a project that was hit can run its code.",
            moves,
        ));
    }
    all.push(step("again", "Check again", "Look once more. Anything that is found again was put back, or was not stopped.", Vec::new()));
    all.push(step(
        "secrets",
        "Replace your secrets",
        "Revoke and replace what this Mac could read, not only what the affected project used, from another device if you can. Start with what gives access to everything else or can spread the malware in your name: sign-ins to email and your password manager, then registry publish tokens, then GitHub.",
        Vec::new(),
    ));
    all.push(step(
        "misuse",
        "Look for what was done",
        "New repositories, workflows, self-hosted runners, releases and published versions under your name, new keys and sign-ins, and the logs of your cloud accounts. Cleaning the Mac does not undo what was already done.",
        Vec::new(),
    ));
    let anything = said || report.traces.iter().any(|t| t.sure && t.remote_access && !t.in_project);
    all.push(match anything {
        true => step(
            "erase",
            "Erase the Mac and install macOS again",
            "What ran could do anything on this Mac, so no cleaning proves that it is gone. Replace your secrets from another device, then erase it.",
            Vec::new(),
        ),
        false => step(
            "erase",
            "If you are not sure, erase the Mac",
            "Cleaning is not proof. If you don’t know what ran, or it could have done anything, replace your secrets from another device, then erase the Mac and install macOS again.",
            Vec::new(),
        ),
    });
    all
}

/// Whether something of this malware is more than a name.
fn confirmed(traces: &[Trace], id: &str) -> bool {
    traces.iter().any(|t| t.id == id && t.sure && !t.in_project)
}

fn stop(traces: &[Trace]) -> Vec<String> {
    let (mut disable, mut processes, mut unload) = (Vec::new(), Vec::new(), Vec::new());
    for t in traces {
        if let Some(s) = t.startup.as_ref().filter(|_| confirmed(traces, t.id)) {
            let (sudo, domain) = if s.daemon { ("sudo ", "system") } else { ("", "gui/$(id -u)") };
            let Some(label) = quoted(&s.label) else { continue };
            disable.push(format!("{sudo}launchctl disable {domain}/{label}"));
            unload.push(format!("{sudo}launchctl bootout {domain}/{label}"));
        }
        if t.what == "running process" && t.place.bytes().all(|b| b.is_ascii_digit()) {
            let pid = &t.place;
            processes.push(format!("ps -o command= -p {pid}"));
            if confirmed(traces, t.id) {
                processes.extend([format!("kill -STOP {pid}"), format!("kill -KILL {pid}")]);
            }
        }
    }
    [disable, processes, unload].concat()
}

fn moves(report: &Report) -> Vec<String> {
    let traces = report.traces.iter().filter(|t| t.what != "running process");
    // A name alone, in a project or of something that nothing else speaks for, is for the person to look at.
    let traces = traces.filter(|t| t.sure || !t.in_project && confirmed(&report.traces, t.id));
    let traces = traces.map(|t| (t.place.as_str(), t.startup.as_ref().is_some_and(|s| s.admin)));
    let copies = report.hits.iter().flat_map(|h| &h.copies);
    let copies = copies.flat_map(|c| std::iter::once(&c.path).chain(&c.also)).map(|p| (p.as_str(), false));
    let mut told = std::collections::BTreeSet::new();
    let mut all = Vec::new();
    for (path, admin) in traces.chain(copies).filter(|(path, _)| told.insert(*path)) {
        let Some(from) = quoted(path) else { continue };
        let name = path.rsplit('/').next().unwrap_or_default();
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "._@-".contains(*c)).take(60).collect();
        let sudo = if admin { "sudo " } else { "" };
        all.push(format!("{sudo}mv -n {from} {REMOVED}/{}-{name}", all.len() + 1));
    }
    if !all.is_empty() {
        all.insert(0, format!("mkdir -p -m 700 {REMOVED}"));
    }
    all
}

/// As one word for the shell. Nothing for a name that was changed to be shown, as a command could not find it.
fn quoted(path: &str) -> Option<String> {
    let odd = path.chars().any(|c| c.is_control() || c == '?' || c == char::REPLACEMENT_CHARACTER);
    (!odd && !path.is_empty()).then(|| format!("'{}'", path.replace('\'', "'\\''")))
}

#[cfg(test)]
mod tests;

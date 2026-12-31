//! `guardian commit-check`: what Git runs before a commit. It ends with 3 to stop one, and with anything else it lets it
//! be made, so a commit never depends on this program or the service working.

use guardian_commit::{Allowed, Check, Finding, Git, Ids};
use serde_json::{Value, json};
use std::{
    error::Error,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

const STOP: i32 = 3;

/// Only a build for development can be told to look elsewhere: whoever could point a released one somewhere else would
/// switch the check off unseen.
fn folder() -> PathBuf {
    let other = cfg!(debug_assertions).then(|| std::env::var_os("GUARDIAN_FOLDER")).flatten();
    other.map_or_else(|| guardian_setup::FOLDER.into(), PathBuf::from)
}

fn ask(folder: &Path, question: &Value) -> Result<Value, Box<dyn Error>> {
    let mut stream = UnixStream::connect(folder.join("control.sock"))?;
    // A commit does not wait for a service that hangs.
    let patience = Some(Duration::from_secs(2));
    stream.set_read_timeout(patience)?;
    stream.set_write_timeout(patience)?;
    stream.write_all(format!("{question}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(stream).take(1 << 16).read_line(&mut line)?;
    let answer: Value = serde_json::from_str(&line)?;
    if let Some(e) = answer["error"].as_str() {
        return Err(e.into());
    }
    Ok(answer)
}

/// Without the service nothing can be allowed, so nothing is stopped either. A sandbox that keeps us from asking is no
/// sign that it is down.
fn is_up(folder: &Path) -> bool {
    UnixStream::connect(folder.join("control.sock")).map_or_else(|e| e.kind() == io::ErrorKind::PermissionDenied, |_| true)
}

pub fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let json = args.iter().any(|a| a == "--json");
    let by_name = args.iter().any(|a| a == "--named");
    let args: Vec<&str> = args.iter().map(String::as_str).filter(|a| !matches!(*a, "--json" | "--named")).collect();
    let folder = folder();
    let git = Git::new(std::env::current_dir()?);
    // What the service published: what a person let through, and whether versions have to be pinned. Without it
    // nothing is stopped, so the default is good enough to warn with.
    let allowed = Allowed::read(&folder.join(guardian_setup::COMMITS));
    let pinned = allowed.as_ref().is_none_or(|a| a.pinned);
    let check = match args[..] {
        [] => guardian_commit::staged(&git, by_name, pinned)?,
        ["refs"] => {
            let mut updates = String::new();
            io::stdin().take(1 << 20).read_to_string(&mut updates)?;
            let now = std::time::UNIX_EPOCH.elapsed()?.as_secs();
            guardian_commit::updates(&git, &updates, i64::try_from(now)?, pinned)?
        }
        ["ask", code, ref reason @ ..] if !reason.is_empty() => {
            ask(&folder, &json!({ "command": "ask-commit", "id": code, "reason": reason.join(" ") }))?;
            println!("Asked. It is not allowed yet: a person decides in Guardian Shield.");
            return Ok(());
        }
        _ => return Err("guardian commit-check [--named] | refs | ask <code> <reason>".into()),
    };
    if report(&git, &folder, allowed, check, json)? {
        std::process::exit(STOP);
    }
    Ok(())
}

/// Whether it is about a version rather than a secret.
fn is_pin(finding: &Finding) -> bool {
    finding.kind.starts_with("unpinned ")
}

/// Tells what was found, and whether the commit has to stop.
fn report(git: &Git, folder: &Path, allowed: Option<Allowed>, check: Check, json: bool) -> Result<bool, Box<dyn Error>> {
    let mut found: Vec<(Finding, Option<Ids>)> = Vec::new();
    let repository = if allowed.is_some() && !check.findings.is_empty() { git.repository()? } else { String::new() };
    for finding in check.findings {
        let ids = allowed.as_ref().map(|a| a.ids(&repository, &finding));
        if !allowed.as_ref().zip(ids.as_ref()).is_some_and(|(a, ids)| a.has(ids)) {
            found.push((finding, ids));
        }
    }
    found.sort_by_key(|(f, _)| !f.stop);
    let unpinned = found.iter().any(|(f, _)| f.stop && is_pin(f));
    let secrets = found.iter().any(|(f, _)| f.stop && !is_pin(f));
    let enforced = (secrets || unpinned) && allowed.is_some() && is_up(folder);
    let listed = enforced
        && {
            let findings: Vec<Value> = found
            .iter()
            .filter(|(f, _)| f.stop)
            .filter_map(|(f, ids)| ids.as_ref().map(|ids| json!({ "id": ids.here, "anywhere": ids.anywhere, "file": f.file, "line": f.line, "kind": f.kind, "hint": f.hint })))
            .take(20)
            .collect();
            ask(folder, &json!({ "command": "commit-stopped", "repository": repository, "findings": findings })).is_ok()
        };
    let code = |ids: &Option<Ids>| ids.as_ref().map_or("", |i| &i.here[..12]).to_owned();
    if json {
        let findings: Vec<Value> = found.iter().map(|(f, ids)| json!({ "file": f.file, "line": f.line, "kind": f.kind, "hint": f.hint, "stops": f.stop && enforced, "code": code(ids) })).collect();
        println!("{}", json!({ "stopped": enforced, "findings": findings, "notes": check.notes }));
        return Ok(enforced);
    }
    if !found.is_empty() {
        let adds = match (secrets, unpinned) {
            (true, true) => "secrets, and definitions that do not pin one version",
            (false, true) => "definitions that do not pin one version",
            _ => "secrets",
        };
        if enforced {
            eprintln!("Guardian Shield stopped this commit: it would add {adds}.");
        } else if secrets || unpinned {
            eprintln!("Guardian Shield cannot reach its service, so it did not stop this commit. Look at these before you share it:");
        } else {
            eprintln!("Guardian Shield: look at these before you share this commit.");
        }
    }
    for (f, ids) in found.iter().take(20) {
        let file: String = f.file.chars().filter(|c| !c.is_control()).collect();
        let at = if f.line > 0 { format!("{file}:{}", f.line) } else { file };
        let how = if !enforced {
            String::new()
        } else if f.stop {
            format!("  [{}]", code(ids))
        } else {
            "  (only a warning)".into()
        };
        eprintln!("  {at}  {}  {}{how}", f.kind, f.hint);
    }
    if found.len() > 20 {
        eprintln!("  and {} more", found.len() - 20);
    }
    check.notes.iter().for_each(|n| eprintln!("Guardian Shield: {n}"));
    if enforced {
        let guardian = folder.join("bin/guardian");
        if secrets {
            eprintln!("Take secrets out and keep them in a password manager. If one was ever pushed, replace it.");
        }
        if unpinned {
            eprintln!(
                "Name one exact version, the full hash of a commit for a GitHub action or a Git address, or the digest of a container image."
            );
        }
        eprintln!("Only a person can let one through: in Guardian Shield, under Secrets > Commits.");
        eprintln!("An agent can ask the person: {} commit-check ask <code> \"why it is harmless\"", guardian.display());
        if !listed {
            eprintln!("The app does not list it yet. Commit once in your own terminal to see it there.");
        }
    }
    Ok(enforced)
}

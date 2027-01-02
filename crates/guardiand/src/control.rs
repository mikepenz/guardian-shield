//! Answers questions of the `guardian` command and of agents: one JSON object per line in, one out.
//!
//! Nothing here can approve, trust or switch anything off. Any program can run the command, also a malicious one.

use crate::{
    commits, exceptions,
    health::{Health, STATE},
    hit,
};
use guardian_core::{
    DAY, Store,
    store::{Stopped, acting},
};
use guardian_proxy::{Error, now, sync::INTERVAL};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case")]
enum Question {
    Status,
    Vulnerabilities {
        project: Option<String>,
    },
    /// Blocks, alerts and new packages since a moment, by default for one day.
    WhatsNew {
        since: Option<i64>,
    },
    /// Why a version was refused, and what to use instead.
    Explain {
        ecosystem: String,
        package: String,
        version: String,
    },
    /// Puts something that waits in front of the person, who alone can allow it.
    RequestApproval {
        ecosystem: String,
        package: String,
        version: String,
        reason: String,
    },
    /// What was changed, when and by whom.
    Audit {
        since: Option<i64>,
    },
    /// The last lines of the log.
    Logs {
        lines: usize,
    },
    /// Which of these versions are malware, for `guardian hit`. It only reads public advisories.
    Malware {
        pins: Vec<hit::Pin>,
    },
    /// Only for root.
    ResetConfirmation,
    /// What the check before a commit stopped, for the person to see.
    CommitStopped {
        repository: String,
        findings: Vec<Stopped>,
    },
    /// Asks the person to let something through that stopped a commit. Only the person can.
    AskCommit {
        id: String,
        reason: String,
    },
}

pub async fn serve(listener: UnixListener, health: Arc<Health>) {
    loop {
        let stream = crate::accept(&listener).await;
        let health = health.clone();
        tokio::spawn(async move { talk(stream, health).await });
    }
}

async fn talk(stream: UnixStream, health: Arc<Health>) -> std::io::Result<()> {
    let peer = stream.peer_cred().ok();
    let root = peer.as_ref().is_some_and(|p| p.uid() == 0);
    // Names the terminal or agent behind a request.
    let who = peer.and_then(|p| p.pid()).map(|p| crate::process::chain(p).join(" > ")).unwrap_or_default();
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    while (&mut stream).take(1 << 16).read_line(&mut line).await? > 0 {
        let answer = match serde_json::from_str(&line) {
            Ok(Question::ResetConfirmation) if !root => Err("This needs an administrator: sudo guardian reset-confirmation".into()),
            Ok(q) => {
                if matches!(q, Question::Status) {
                    health.check().await;
                }
                tokio::task::block_in_place(|| acting(&who, || answer(&health.store, q)))
            }
            Err(e) => Err(e.into()),
        };
        let answer = answer.unwrap_or_else(|e| json!({ "error": e.to_string() }));
        stream.write_all(format!("{answer}\n").as_bytes()).await?;
        line.clear();
    }
    Ok(())
}

/// So that nobody is worn down by questions, or the history filled up.
fn asked_lately(store: &Store) -> Result<(), Error> {
    let lately: i64 = store.query("SELECT COUNT(*) FROM audit WHERE action = 'request' AND at > ?1", [now() - 3600], |r| r.get(0))?[0];
    if lately >= 30 {
        return Err("Too many questions in the last hour. Tell the person instead.".into());
    }
    Ok(())
}

pub fn protection(store: &Store) -> Result<String, Error> {
    Ok(store.state(STATE)?.as_deref().map_or("unknown", |s| s.split(' ').next().unwrap_or_default()).to_owned())
}

/// Tools that ended the connection when they saw our certificate, and still would. One that has downloaded for the same
/// project and ecosystem since then works by now.
pub fn not_set_up(store: &Store, since: i64) -> Result<Vec<Value>, Error> {
    const STILL: &str = "SELECT tool, project, detail, at FROM
         (SELECT tool, project, eco, detail, MAX(at) AS at FROM event WHERE at > ?1 AND result = 'untrusted' GROUP BY 1,2,3,4) f
         WHERE NOT EXISTS(SELECT 1 FROM event e WHERE e.at > f.at AND e.result IN ('ok','warn') AND e.tool = f.tool AND e.project = f.project AND e.eco = f.eco)
         ORDER BY 4 DESC LIMIT 50";
    let mut all = store.query(STILL, [since], |r| {
        Ok(json!({"tool": r.get::<_, String>(0)?, "project": r.get::<_, String>(1)?, "host": r.get::<_, String>(2)?, "at": r.get::<_, i64>(3)?}))
    })?;
    all.retain(|v| !exceptions::settles(v["tool"].as_str().unwrap_or_default(), v["host"].as_str().unwrap_or_default()));
    Ok(all)
}

pub fn status(store: &Store) -> Result<Value, Error> {
    answer(store, Question::Status)
}

fn answer(store: &Store, q: Question) -> Result<Value, Error> {
    let count = |sql: &str, since: i64| -> Result<i64, Error> { Ok(store.query(sql, [since], |r| r.get(0))?.pop().unwrap_or(0)) };
    Ok(match q {
        Question::Status => {
            store.flush();
            let week = now() - 7 * DAY;
            json!({
                "protection": protection(store)?,
                "tools_ask": store.state(crate::local::ADDRESS)?.filter(|a| !a.is_empty()),
                "port_taken": store.state(crate::local::TAKEN)?.is_some_and(|t| !t.is_empty()),
                "wait_days": store.policy().min_age / DAY,
                "advisories": count("SELECT COUNT(*) FROM advisory WHERE ?1 IS NOT NULL", 0)?,
                // So that the app asks again when the feeds bring something.
                "news": count("SELECT COUNT(*) FROM news WHERE ?1 IS NOT NULL", 0)?,
                "advisories_checked": store.state("osv_checked")?.and_then(|t| t.parse::<i64>().ok()),
                "advisory_interval": store.setting(INTERVAL)?.unwrap_or(3600),
                "packages": count("SELECT COUNT(DISTINCT eco || package || version) FROM used WHERE last > ?1", 0)?,
                "blocked_this_week": count("SELECT COUNT(*) FROM event WHERE at > ?1 AND result NOT IN ('ok','warn','untrusted')", week)?,
                "other_machines": store.state(crate::machines::STATE)?.and_then(|n| n.parse::<u32>().ok()).unwrap_or(0),
                "mirrors": crate::mirrors::list(store)?,
                "open_alerts": count("SELECT COUNT(*) FROM alert WHERE done = ?1", 0)?,
                "revoke_warning": crate::app::revoke::warning(store, false, now())?,
                "incident": store.incident()?,
            })
        }
        Question::Vulnerabilities { project } => {
            let found = crate::app::findings(store, project.as_deref())?;
            let warning = crate::app::revoke::warning(store, found.iter().any(|f| f.malware), now())?;
            json!({ "vulnerabilities": found, "folders": store.folders()?, "revoke_warning": warning, "incident": store.incident()? })
        }
        Question::WhatsNew { since } => {
            store.flush();
            let since = since.unwrap_or(now() - DAY);
            let blocked = store.query(
                "SELECT eco, package, version, result, detail, project, tool, MAX(at) FROM event WHERE at > ?1 AND result NOT IN ('ok','warn','untrusted') GROUP BY 1,2,3,4,6 ORDER BY 8 DESC LIMIT 200",
                [since],
                |r| Ok(json!({"ecosystem": r.get::<_, String>(0)?, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "reason": r.get::<_, String>(3)?, "detail": r.get::<_, String>(4)?, "project": r.get::<_, String>(5)?, "tool": r.get::<_, String>(6)?, "at": r.get::<_, i64>(7)?})),
            )?;
            let alerts = store.query("SELECT eco, package, version, advisory, malware, at FROM alert WHERE at > ?1 ORDER BY malware DESC, at DESC LIMIT 200", [since], |r| {
                Ok(json!({"ecosystem": r.get::<_, String>(0)?, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "advisory": r.get::<_, String>(3)?, "malware": r.get::<_, bool>(4)?, "at": r.get::<_, i64>(5)?}))
            })?;
            let new = store.query("SELECT eco, package, version, MIN(first) FROM used GROUP BY 1,2,3 HAVING MIN(first) > ?1 AND MAX(count) > 0 ORDER BY 4 DESC LIMIT 500", [since], |r| {
                Ok(json!({"ecosystem": r.get::<_, String>(0)?, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?}))
            })?;
            json!({ "since": since, "not_set_up": not_set_up(store, since)?, "alerts": alerts, "blocked": blocked, "new_packages": new, "revoke_warning": crate::app::revoke::warning(store, false, now())? })
        }
        Question::Audit { since } => crate::app::history(store, since.unwrap_or(now() - 30 * DAY))?,
        Question::Malware { pins } => hit::malware(store, &pins)?,
        Question::Logs { lines } => {
            let file = store.path().with_file_name(crate::LOG);
            json!({ "file": file, "lines": guardian_log::tail(&file, lines.min(10_000))? })
        }
        Question::ResetConfirmation => crate::app::reset_confirmation(store)?,
        Question::CommitStopped { repository, findings } => {
            commits::stopped(store, &repository, findings, now())?;
            json!({ "ok": true })
        }
        Question::AskCommit { id, reason } => {
            asked_lately(store)?;
            commits::ask(store, &id, &reason)?;
            store.audit(
                "request",
                &format!("a commit with {id}: {}", reason.chars().filter(|c| !c.is_control()).take(200).collect::<String>()),
            )?;
            json!({ "asked": true, "next": "A person has to allow it in Guardian Shield under Secrets > Commits. Do not try to get around the check." })
        }
        Question::Explain { ecosystem, package, version } => crate::app::explain(store, &ecosystem, &package, &version)?,
        Question::RequestApproval { ecosystem, package, version, reason } => {
            asked_lately(store)?;
            // Shown as the words of an agent. One line, so it cannot look like a part of the app.
            let reason: String = reason.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
            let package = guardian_registry::by_id(&ecosystem).ok_or("unknown ecosystem")?.normalize(&package);
            if !store.ask_for(&ecosystem, &package, &version, reason.trim())? {
                return Err("This version does not wait. Run the install first, then ask.".into());
            }
            store.audit("request", &format!("{ecosystem} {package} {version}: {}", reason.trim()))?;
            json!({ "asked": true, "next": "A person has to allow it in Guardian Shield. Do not wait for it, use an older version or tell them." })
        }
    })
}

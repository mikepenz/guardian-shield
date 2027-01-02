//! What the app can ask and do. Everything that loosens protection is only here, behind a check of who is asking.
//! The app asks for Touch ID before it sends such a command.

use crate::{
    commits, control,
    health::{Health, STATE},
    mirrors::{Login, Mirrors},
    peer::App,
    pin, process,
    repositories::{Found, Repositories},
    shown::shown,
};
use guardian_core::hold::{LONGEST, MINUTES};
use guardian_core::store::PINNED;
use guardian_core::{
    DAY, Reason, Store,
    advisory::{Problem, Severity, problems, update_to},
    policy::{Approval, Date, Trust},
    store::{ARCHIVED, RULES_FOR},
    store::{Download, Finding, Moved, Stamped, Waiting, acting},
};
use guardian_proxy::{Error, now, sync::INTERVAL};
use guardian_registry::{by_id, exploited, news};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::watch,
};

#[derive(Deserialize, Debug)]
#[serde(tag = "command", rename_all = "kebab-case")]
enum Command {
    /// From now on, one line whenever something changed.
    Watch,
    Overview,
    /// What comes through right now, second by second. Asked every second by an open window.
    Live,
    /// What to notify about since a moment.
    Notices {
        since: i64,
    },
    Packages {
        search: String,
        ecosystem: Option<String>,
        project: Option<String>,
        state: String,
        /// Also what only archived projects use. A chosen project is always shown.
        #[serde(default)]
        archived: bool,
    },
    /// Everything about one version, or about a package if the version is empty.
    Details {
        ecosystem: String,
        package: String,
        version: String,
    },
    /// What was reported in the last days.
    Feed {
        #[serde(default)]
        ecosystem: Option<String>,
        /// Also of ecosystems that nothing on this Mac is from.
        #[serde(default)]
        all: bool,
        /// Also what is rated lower than high, or not at all.
        #[serde(default)]
        every: bool,
    },
    /// The feeds, what a person wants to be told about, and what that would have been lately.
    Alerts,
    /// The words of that list, all of them.
    AlertWords {
        words: Vec<String>,
    },
    /// Searches the whole advisory database.
    Advisories {
        search: String,
        ecosystem: Option<String>,
    },
    Projects,
    /// Everything the lockfiles of a project name, or what lies in a cache if the project is empty.
    Import {
        ecosystem: String,
        project: String,
        at: i64,
        pins: Vec<(String, String)>,
    },
    Imported,
    /// Every download that did not pass through us and is on the Mac now, to compare with the list of its source.
    Downloads {
        ecosystem: String,
        files: Vec<Download>,
    },
    /// What versions stand for according to all lockfiles that were just read, at once, so none counts as seen first.
    Stamps {
        ecosystem: String,
        found: Vec<Stamped>,
    },
    /// Says that what a moved version stands for now is fine, or without a reason that it is not.
    MovedFine {
        ecosystem: String,
        package: String,
        version: String,
        stands_for: Vec<String>,
        reason: Option<String>,
    },
    /// Names a project folder. Without `part_of`, what it belongs to stays as it is.
    NameProject {
        path: String,
        name: String,
        part_of: Option<String>,
    },
    /// Says that a person is done with a project, or not any more.
    ArchiveProject {
        path: String,
        on: bool,
    },
    /// Marks an advisory as not relevant for a project, or without a reason as relevant again.
    NotRelevant {
        project: String,
        ecosystem: String,
        package: String,
        advisory: String,
        reason: Option<String>,
    },
    Statistics {
        days: i64,
    },
    Settings,
    History {
        days: i64,
    },

    KeepWaiting {
        ecosystem: String,
        package: String,
        version: String,
    },
    /// Takes everything off the list of approvals, without a decision.
    ClearWaiting,
    /// Whether the person can be told right now. Said again and again, and only then does a refusal wait for them.
    CanTell {
        on: bool,
    },
    /// Takes the failed downloads of one program off the list, or all of them.
    ForgetFailed {
        program: Option<String>,
    },
    Allow {
        ecosystem: String,
        package: String,
        version: String,
        /// For one download only, without an approval that stays.
        #[serde(default)]
        once: bool,
    },
    AllowAll {
        minutes: i64,
    },
    Resume,
    Revoke {
        id: i64,
    },
    Trust {
        ecosystem: String,
        pattern: String,
    },
    Untrust {
        ecosystem: String,
        pattern: String,
    },
    /// Never allows packages (`deny`), or allows them without a signature (`unsigned`).
    Rule {
        kind: String,
        ecosystem: String,
        pattern: String,
        on: bool,
    },
    Set {
        key: String,
        value: i64,
    },
    Protection {
        on: bool,
    },
    /// The check for secrets before commits, the one of commits that skip hooks (`skipped`), or its warnings about
    /// passwords by name (`named`). The app changes the settings of Git, which are the person's. This checks who agreed
    /// and keeps it in the history.
    CommitCheck {
        #[serde(default)]
        skipped: bool,
        #[serde(default)]
        named: bool,
        on: bool,
    },
    /// The fingerprints known to macOS, if only those may confirm. Without them, the password of the Mac counts as well.
    /// With a PIN, only that one counts.
    ConfirmWith {
        fingerprints: Option<String>,
        pin: Option<String>,
    },
    /// Whether a person knows the PIN.
    CheckPin {
        pin: String,
    },
    /// How well this Mac is set up. Not for agents, since it tells where the Mac is weak.
    Posture,
    /// Every registry and the mirror that stands in for it.
    Mirrors,
    /// Without an address, the public registry is used again.
    SetMirror {
        registry: String,
        url: Option<String>,
        login: Login,
    },
    /// Repositories besides the public ones, and what is done about each.
    Repositories,
    FoundRepositories {
        found: Vec<Found>,
    },
    /// Makes the certificate for checking exactly these. It changes nothing until a person trusts it.
    PrepareRepositories {
        ids: Vec<i64>,
    },
    /// Checks exactly these from now on.
    CoverRepositories {
        ids: Vec<i64>,
    },
    /// Whether one may be used without encryption.
    AllowRepository {
        id: i64,
        on: bool,
    },
    /// Whether new versions of one have to wait.
    RepositoryWaits {
        id: i64,
        on: bool,
    },
    /// What stopped commits, and what a person let through.
    Commits,
    /// Lets what stopped a commit through, in its file or everywhere.
    AllowSecret {
        id: String,
        everywhere: bool,
    },
    DisallowSecret {
        id: String,
    },
    DismissStopped {
        id: String,
    },
}

/// State: empty when the password may confirm too.
const FINGERPRINTS: &str = "fingerprints";
/// Setting: write every single download into the log.
pub const DETAILED: &str = "detailed_log";
const RESET: &str = "confirmation_reset";

/// The way out when the sensor fails. The caller made sure that an administrator asks.
pub fn reset_confirmation(store: &Store) -> Result<Value, Error> {
    store.set_rule(FINGERPRINTS, "", "confirm-with", "the password again, reset by an administrator")?;
    pin::set(store, None, "no PIN, reset by an administrator")?;
    store.set_state(RESET, &now().to_string())?;
    Ok(json!({ "ok": true }))
}

pub async fn serve(
    listener: UnixListener,
    health: Arc<Health>,
    mirrors: Arc<Mirrors>,
    repositories: Arc<Repositories>,
    changes: watch::Receiver<()>,
) {
    loop {
        let stream = crate::accept(&listener).await;
        let (health, mirrors, repositories, changes) = (health.clone(), mirrors.clone(), repositories.clone(), changes.clone());
        // Looking at who it is takes a moment, which the next one in line must not wait for.
        tokio::spawn(async move {
            let Some(app) = tokio::task::block_in_place(|| App::new(&stream)) else {
                let who = stream.peer_cred().ok().and_then(|p| p.pid()).map(|p| process::chain(p).join(" > ")).unwrap_or_default();
                guardian_log::warn!(who, "refused a program that pretends to be the app");
                return Ok(());
            };
            talk(stream, app, health, mirrors, repositories, changes).await
        });
    }
}

async fn talk(
    stream: UnixStream,
    app: App,
    health: Arc<Health>,
    mirrors: Arc<Mirrors>,
    repositories: Arc<Repositories>,
    mut changes: watch::Receiver<()>,
) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    stream.write_all(format!("{}\n", json!({ "word": app.word })).as_bytes()).await?;
    let mut line = String::new();
    // A lockfile can name thousands of packages.
    while (&mut stream).take(1 << 24).read_line(&mut line).await? > 0 {
        let message: Value = serde_json::from_str(&line).unwrap_or_default();
        if !app.sent(stream.get_ref(), message["word"].as_str()) {
            guardian_log::warn!("refused a command that the app did not send itself");
            return stream.write_all(b"{\"error\":\"this did not come from the app\"}\n").await;
        }
        let agreed = tokio::task::block_in_place(|| agreed(&health.store, || repositories.all(), &message));
        let who = match agreed {
            Ok(who) => who,
            Err(e) => {
                stream.write_all(format!("{}\n", json!({ "error": e.to_string() })).as_bytes()).await?;
                line.clear();
                continue;
            }
        };
        let command = serde_json::from_value(message);
        if matches!(command, Ok(Command::Watch)) {
            changes.mark_unchanged();
            while changes.changed().await.is_ok() {
                stream.write_all(b"{}\n").await?;
                // An install changes something hundreds of times per second.
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
            return Ok(());
        }
        let switched = matches!(command, Ok(Command::Protection { .. }));
        let answer = match command {
            Ok(Command::Mirrors) => mirrors.all(),
            Ok(Command::SetMirror { registry, url, login }) => {
                let changed = tokio::task::block_in_place(|| acting(&who, || mirrors.set(&registry, url.as_deref(), login)));
                match changed {
                    Ok(()) => Ok(json!({ "ok": true, "warning": mirrors.problem(&registry).await })),
                    Err(e) => Err(e),
                }
            }
            command => command.map_err(Error::from).and_then(|c| {
                tokio::task::block_in_place(|| {
                    acting(&who, || {
                        let ok = |()| json!({ "ok": true });
                        match c {
                            Command::Repositories => repositories.all(),
                            Command::FoundRepositories { found } => repositories.found(found).map(ok),
                            Command::PrepareRepositories { ids } => repositories.prepare(&ids),
                            Command::CoverRepositories { ids } => repositories.cover(&ids).map(ok),
                            Command::AllowRepository { id, on } => repositories.allow(id, on).map(ok),
                            Command::RepositoryWaits { id, on } => repositories.waits(id, on).map(ok),
                            // A setting can change what the extension has to hand over.
                            c @ Command::Set { .. } => answer(&health.store, c).and_then(|a| repositories.refresh().map(|()| a)),
                            c => answer(&health.store, c),
                        }
                    })
                })
            }),
        };
        if switched {
            health.check().await;
        }
        let answer = answer.unwrap_or_else(|e| json!({ "error": e.to_string() }));
        stream.write_all(format!("{answer}\n").as_bytes()).await?;
        line.clear();
    }
    Ok(())
}

/// Who stands behind a command, for the history. An error if a person has to agree and did not. A PIN is checked here, with
/// the command itself. How else a person agreed, only our app can tell.
fn agreed(store: &Store, repositories: impl FnOnce() -> Result<Value, Error>, message: &Value) -> Result<String, Error> {
    let now_is = match guardian_consent::compared_with(message) {
        Some("settings") => settings(store, now())?,
        Some(_) => repositories()?,
        None => Value::Null,
    };
    let Some(reason) = guardian_consent::reason(message, &now_is) else { return Ok("the app".into()) };
    // It loosens nothing by itself.
    if message["command"] == "check-pin" {
        return Ok("the app".into());
    }
    if pin::is_set(store)? {
        let Some(proof) = message["proof"].as_str() else {
            guardian_log::warn!("refused without the PIN: {reason}");
            return Err("pin-needed".into());
        };
        pin::check(store, proof, now())?;
        return Ok("a person, with the PIN".into());
    }
    message["confirmed"].as_str().map(|how| format!("a person, with {how}")).ok_or_else(|| "not-confirmed".into())
}

fn answer(store: &Store, command: Command) -> Result<Value, Error> {
    let now = now();
    let eco = |id: &str| by_id(id).map(|e| e.id().to_owned()).ok_or("unknown ecosystem");
    let done = Ok(json!({ "ok": true }));
    match command {
        Command::Watch | Command::Mirrors | Command::SetMirror { .. } => unreachable!("answered by the caller"),
        Command::Repositories
        | Command::FoundRepositories { .. }
        | Command::PrepareRepositories { .. }
        | Command::CoverRepositories { .. } => unreachable!("answered by the caller"),
        Command::AllowRepository { .. } | Command::RepositoryWaits { .. } => unreachable!("answered by the caller"),
        Command::Commits => commits::list(store, now),
        Command::AllowSecret { id, everywhere } => {
            store.let_through(&id, everywhere, now).map_err(|_| "This is not in the list any more. Commit again, then allow it.")?;
            commits::publish(store)?;
            done
        }
        Command::DisallowSecret { id } => {
            store.no_longer_let_through(&id)?;
            commits::publish(store)?;
            done
        }
        Command::DismissStopped { id } => {
            store.dismiss_stopped(&id)?;
            done
        }
        Command::Overview => overview(store, now),
        Command::Live => Ok(serde_json::to_value(store.live(now))?),
        Command::Notices { since } => notices(store, since, now),
        Command::Packages { search, ecosystem, project, state, archived } => {
            let ask = Ask { search: &search, eco: ecosystem.as_deref(), project: project.as_deref(), state: &state, archived };
            packages(store, &ask, now)
        }
        Command::ArchiveProject { path, on } => {
            if path.is_empty() {
                return Err("A project is needed".into());
            }
            store.archive(&path, on)?;
            done
        }
        Command::Details { ecosystem, package, version } => details(store, &ecosystem, &package, &version),
        Command::Alerts => alerts::alerts(store, now),
        Command::AlertWords { words } => {
            store.set_alert_words(&alerts::tidy(&words)?)?;
            done
        }
        Command::Feed { ecosystem, all, every } => feed::feed(store, &feed::Ask { eco: ecosystem.as_deref(), all, every }, now),
        Command::Advisories { search, ecosystem } => advisories(store, search.trim(), ecosystem.as_deref()),
        Command::Projects => projects(store),
        Command::Import { ecosystem, project, at, pins } => {
            let pins = addons::accepted(by_id(&ecosystem).ok_or("unknown ecosystem")?, &project, pins)?;
            store.import(&eco(&ecosystem)?, &project, at.min(now), &pins)?;
            done
        }
        Command::Downloads { ecosystem, files } => {
            downloads(store, &ecosystem, files, now)?;
            done
        }
        Command::Stamps { ecosystem, found } => {
            stamps(store, &ecosystem, found, now)?;
            done
        }
        Command::MovedFine { ecosystem, package, version, stands_for, reason } => {
            let eco = by_id(&ecosystem).ok_or("unknown ecosystem")?;
            let reason = reason.map(|r| r.trim().chars().filter(|c| !c.is_control()).take(200).collect::<String>());
            if reason.as_deref() == Some("") {
                return Err("A reason is needed".into());
            }
            store.moved_fine(eco, &eco.normalize(&package), &version, &stands_for, reason.as_deref(), now)?;
            done
        }
        Command::Imported => {
            store.imported(now)?;
            done
        }
        Command::NotRelevant { project, ecosystem, package, advisory, reason } => {
            let eco = by_id(&ecosystem).ok_or("unknown ecosystem")?;
            let package = eco.normalize(&package);
            let reason = reason.map(|r| r.trim().chars().filter(|c| !c.is_control()).take(200).collect::<String>());
            if reason.is_some() {
                if project.is_empty() || reason.as_deref() == Some("") {
                    return Err("A project and a reason are needed".into());
                }
                let all = store.advisories(eco, &package)?;
                let problem = problems(eco, &all, "").into_iter().find(|p| p.is(&advisory)).ok_or("This advisory is not known")?;
                if problem.malware() {
                    return Err("Malware is always relevant".into());
                }
            }
            store.mark_irrelevant(&project, eco.id(), &package, &advisory, reason.as_deref(), now)?;
            done
        }
        Command::NameProject { path, name, part_of } => {
            let folders = store.folders()?;
            if let Some(p) = part_of.as_deref().filter(|p| !p.is_empty())
                && (p == path || folders.iter().any(|f| (f.path == p && !f.part_of.is_empty()) || f.part_of == path))
            {
                return Err("A project that belongs to another one cannot have parts itself".into());
            }
            let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
            store.name_folder(&path, &name, part_of.as_deref())?;
            done
        }
        Command::Posture => Ok(serde_json::to_value(guardian_posture::look(&guardian_posture::Mac::this(), guardian_posture::SUDO))?),
        Command::Statistics { days } => {
            let days = days.clamp(1, 366);
            // Figures that a second can not change. A year is worked out less often than a week, as it takes longer.
            let ttl = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(if days > 90 { 10 } else { 3 }) };
            crate::answers::kept(store.path(), days, ttl, || statistics(store, days, now))
        }
        Command::Settings => settings(store, now),
        Command::History { days } => history(store, now - days * DAY),

        Command::KeepWaiting { ecosystem, package, version } => {
            store.keep_waiting(&ecosystem, &package, &version)?;
            done
        }
        Command::CanTell { on } => {
            store.holds().listening(on, now);
            done
        }
        Command::ClearWaiting => {
            store.clear_waiting(now)?;
            done
        }
        Command::ForgetFailed { program } => {
            store.forget_untrusted(program.as_deref())?;
            done
        }
        Command::Allow { ecosystem, package, version, once } => {
            let known = by_id(&ecosystem).ok_or("unknown ecosystem")?;
            // Typed by hand, it may be written another way than the registry does.
            let (package, version) = (known.normalize(package.trim()), version.trim());
            if package.is_empty() || version.is_empty() {
                return Err("A package and a version are needed".into());
            }
            if once {
                store.approve_once(known.id(), &package, version, now)?;
            } else {
                store.approve_version(known.id(), &package, version, now)?;
            }
            done
        }
        Command::AllowAll { minutes } => {
            store.approve(&Approval { expires: Some(now + minutes.clamp(1, 60) * 60), ..Default::default() })?;
            done
        }
        Command::Resume => {
            store.resume()?;
            done
        }
        Command::Revoke { id } => {
            store.revoke(id)?;
            done
        }
        Command::Trust { ecosystem, pattern } => {
            let known = by_id(&ecosystem).ok_or("unknown ecosystem")?;
            store.trust(known.id(), &tidied(known, &pattern)?)?;
            done
        }
        Command::Rule { kind, ecosystem, pattern, on } => {
            if !RULES_FOR.contains(&kind.as_str()) {
                return Err("not-a-pattern".into());
            }
            let known = by_id(&ecosystem).ok_or("unknown ecosystem")?;
            store.rule(&kind, &ecosystem, &tidied(known, &pattern)?, on)?;
            done
        }
        Command::Untrust { ecosystem, pattern } => {
            store.untrust(&ecosystem, &pattern)?;
            done
        }
        // One answer for every ecosystem.
        Command::Set { key, value } if key == "signed" => {
            store.set_for_all(&key, i64::from(value != 0))?;
            done
        }
        Command::Set { key, value } => {
            let value = match key.as_str() {
                "min_age" if value == 0 => 0,
                "min_age" => value.clamp(DAY, 90 * DAY),
                "block_critical" | "block_high" | "require_https" | "old_signatures" | PINNED | DETAILED => i64::from(value != 0),
                INTERVAL => value.clamp(3600, DAY),
                KEEP_DELETED => value.clamp(0, 365),
                MINUTES => value.clamp(0, LONGEST),
                key if key.strip_prefix("feed:").is_some_and(|f| news::by_id(f).is_some()) => i64::from(value != 0),
                // Any rating, high or critical for the list. Never, high or critical for the rest.
                "alert_list" | "alert_rest" if matches!(value, 0 | 3 | 4) => value,
                key if known(key) => i64::from(value != 0),
                _ => return Err("unknown setting".into()),
            };
            store.set(&key, value)?;
            // What a feed brought goes with it.
            if let Some(feed) = key.strip_prefix("feed:").and_then(news::by_id).filter(|_| value == 0) {
                store.clear_news(feed)?;
            }
            if key == DETAILED {
                guardian_log::detailed(value != 0);
            }
            // The check before commits reads it from the file.
            if key == PINNED {
                commits::publish(store)?;
            }
            done
        }
        Command::CheckPin { pin } => {
            pin::check(store, &pin, now)?;
            done
        }
        Command::ConfirmWith { fingerprints, pin } => {
            let how = match (&fingerprints, &pin) {
                (_, Some(_)) => "only the PIN",
                (Some(_), None) => "only a fingerprint",
                (None, None) => "a fingerprint or the password",
            };
            if pin.is_some() || pin::is_set(store)? {
                pin::set(store, pin.as_deref(), how)?;
            }
            store.set_rule(FINGERPRINTS, fingerprints.as_deref().unwrap_or_default(), "confirm-with", how)?;
            done
        }
        Command::CommitCheck { skipped, named, on } => {
            let (what, how) = match (named, skipped) {
                (true, _) => ("passwords by name", "warned about"),
                (false, true) => ("commits that skip hooks", "checked"),
                (false, false) => ("commits", "checked"),
            };
            store.audit("commit-check", &format!("{what} are {}{how}", if on { "" } else { "not " }))?;
            done
        }
        Command::Protection { on } => {
            store.set("off", i64::from(!on))?;
            done
        }
    }
}

/// A pattern of packages that a person typed, written as the registry writes names. An error if it can not stand for
/// anything, or would stand for everything.
fn tidied(eco: &dyn guardian_registry::Ecosystem, pattern: &str) -> Result<String, Error> {
    let pattern = pattern.trim();
    if !Trust::is_pattern(pattern) {
        return Err("not-a-pattern".into());
    }
    Ok(if pattern.ends_with('*') { pattern.to_owned() } else { eco.normalize(pattern) })
}

fn name(id: &str) -> &str {
    by_id(id).map_or(id, |e| e.name())
}

/// Until when nothing has to wait, if someone paused it.
fn paused_until(store: &Store, now: i64) -> Result<Option<i64>, Error> {
    let all = store.approvals(now)?.into_iter().filter(|(_, a)| a.eco.is_none() && a.package.is_none() && a.version.is_none());
    Ok(all.filter_map(|(_, a)| a.expires).max())
}

/// What waits for a person: without what they took off the list and was not asked for since.
fn pending(store: &Store, now: i64) -> Result<Vec<Waiting>, Error> {
    let cleared = store.cleared()?;
    let mut all = store.waiting(now)?;
    all.retain(|w| w.at > cleared);
    Ok(all)
}

fn overview(store: &Store, now: i64) -> Result<Value, Error> {
    let waiting = pending(store, now)?;
    let since = now - DAY;
    let rows = store.query(
        "SELECT eco, (at - ?1) / 3600, result IN ('ok','warn'), result, COUNT(*), SUM(bytes) FROM event
         WHERE at > ?1 AND result != 'untrusted' GROUP BY 1, 2, 4",
        [since],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        },
    )?;
    let projects: HashMap<String, i64> = store
        .query("SELECT eco, COUNT(DISTINCT project) FROM event WHERE at > ?1 AND project != '' GROUP BY 1", [since], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .into_iter()
        .collect();
    let bytes: i64 = rows.iter().filter(|r| r.2).map(|r| r.5).sum();
    let lanes: Vec<Value> = shown(store)?
        .iter()
        .filter(|e| e.passes_through())
        .map(|e| {
            let (mut bars, mut marks) = ([0i64; 24], Vec::new());
            for (_, hour, passed, result, n, _) in rows.iter().filter(|r| r.0 == e.id()) {
                let hour = (*hour).clamp(0, 23);
                if *passed {
                    bars[hour as usize] += n;
                } else {
                    marks.push(json!({ "hour": hour, "bad": !matches!(result.as_str(), "too-new" | "unknown-date" | "unsigned" | "other-signer") }));
                }
            }
            json!({ "id": e.id(), "name": e.name(), "bars": bars, "marks": marks, "projects": projects.get(e.id()).unwrap_or(&0) })
        })
        .collect();
    // Without what came through after it was refused. That is never so for malware.
    let mut blocked = store.query(
        "SELECT * FROM (SELECT eco, package, version, project, tool, result, detail, MAX(at) AS last FROM event
           WHERE at > ?1 AND result IN ('malware','bad-signature','vulnerable','insecure','denied') GROUP BY 1,2,3,4) b
         WHERE result = 'malware' OR NOT EXISTS(SELECT 1 FROM used u WHERE u.eco=b.eco AND u.package=b.package AND u.version=b.version AND u.last >= b.last)
         ORDER BY last DESC LIMIT 50",
        [now - 30 * DAY],
        |r| {
            let eco: String = r.get(0)?;
            Ok(json!({ "ecosystem": eco, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "project": r.get::<_, String>(3)?,
                "tool": r.get::<_, String>(4)?, "reason": r.get::<_, String>(5)?, "advisory": r.get::<_, String>(6)?, "at": r.get::<_, i64>(7)?,
                "url": by_id(&eco).map(|e| e.advisory_page(&r.get::<_, String>(6).unwrap_or_default())) }))
        },
    )?;
    // What a person has allowed since then does not need them any more.
    let policy = store.policy();
    blocked.retain(|b| {
        let text = |k: &str| b[k].as_str().unwrap_or_default();
        text("reason") != "vulnerable" || !policy.is_approved(text("ecosystem"), text("package"), text("version"), now)
    });
    find_owners(store)?;
    tidy(store, now)?;
    let mut findings = findings(store, None)?;
    let aside = store.archived()?;
    findings.retain(|f| f.malware || concerns(&f.projects, &aside));
    // A copy of unknown origin is compared with every gallery that could hold it. It is still one thing to remove.
    let thing = |f: &Finding| by_id(f.ecosystem).and_then(|e| e.add_on()).map_or(f.ecosystem, |a| a.noun);
    let mut told = HashSet::new();
    let malware: Vec<&Finding> =
        findings.iter().filter(|f| f.malware && told.insert((thing(f), &f.package, &f.version, &f.projects))).collect();
    let mut status = control::status(store)?;
    status["off"] = store.policy().off.into();
    status["tools_ask"] = store.state(crate::local::ADDRESS)?.filter(|a| !a.is_empty()).into();
    status["paused_until"] = paused_until(store, now)?.into();
    Ok(json!({
        "now": now, "folders": store.folders()?, "status": status, "lanes": lanes, "bytes": bytes, "waiting": waiting, "blocked": blocked, "cleared": store.cleared()?, "not_set_up": control::not_set_up(store, now - DAY)?,
        "problems": findings.iter().map(|f| (thing(f), &f.package, &f.version)).collect::<HashSet<_>>().len(),
        "fixable": findings.iter().filter(|f| f.fixed_in.is_some()).map(|f| (thing(f), &f.package, &f.version)).collect::<HashSet<_>>().len(),
        "differing": differing(store, 0)?, "moved": moved(store, 0)?, "malware": malware,
        "revoke_warning": revoke::warning(store, findings.iter().any(|f| f.malware), now)?,
    }))
}

/// Whether a folder was deleted. One on a drive that is not connected was not.
fn is_gone(path: &str) -> bool {
    let missing = |p: &Path| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let path = Path::new(path);
    let drive = path.starts_with("/Volumes").then(|| path.iter().take(3).collect::<PathBuf>());
    missing(path) && !drive.is_some_and(|d| missing(&d))
}

/// How many days a project is kept after its folder was deleted.
const KEEP_DELETED: &str = "keep_deleted";

fn keep_deleted(store: &Store) -> Result<i64, Error> {
    Ok(store.setting(KEEP_DELETED)?.unwrap_or(14))
}

fn deleted(store: &Store) -> Result<HashMap<String, i64>, Error> {
    Ok(store.query("SELECT path, since FROM deleted", [], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect())
}

/// Lets go of projects some time after their folder was deleted, which is common for scratch folders.
fn tidy(store: &Store, now: i64) -> Result<(), Error> {
    let mut gone = store.query(
        "SELECT DISTINCT project FROM used WHERE project != '' AND eco NOT IN (SELECT value FROM json_each(?)) UNION SELECT project FROM held WHERE project != ''",
        [addons::ids()],
        |r| r.get::<_, String>(0),
    )?;
    gone.retain(|p| is_gone(p));
    store.note_deleted(&gone, now)?;
    let (since, keep) = (deleted(store)?, keep_deleted(store)? * DAY);
    let (old, kept): (Vec<_>, Vec<_>) = gone.into_iter().partition(|p| since.get(p).is_some_and(|s| s + keep <= now));
    for path in old {
        store.forget_project(&path)?;
    }
    for f in store.folders()?.into_iter().filter(|f| !kept.contains(&f.path)) {
        // A linked scratch folder tells what the others of its session belong to, so it stays as long as the session.
        let root = process::scratch_root(Path::new(&f.path));
        if is_gone(&f.path) && root.is_none_or(|r| is_gone(&r.to_string_lossy())) {
            store.forget_folder(&f.path)?;
        }
    }
    Ok(())
}

/// Known problems that matter now. Malware always does: it may have run already.
/// Others do not in a cache that nobody uses, and in a deleted folder only when they were reported after that.
pub fn findings(store: &Store, project: Option<&str>) -> Result<Vec<Finding>, Error> {
    Ok(judged(store, project)?.0)
}

/// A finding that a person marked as not relevant for one project.
#[derive(serde::Serialize)]
struct Marked {
    #[serde(flatten)]
    finding: Finding,
    reason: String,
    /// Where it was marked: the project itself, or the one it belongs to.
    from: String,
}

/// The findings that matter, and those that were marked as not relevant.
fn judged(store: &Store, project: Option<&str>) -> Result<(Vec<Finding>, Vec<Marked>), Error> {
    let owners: HashMap<_, _> = store.folders()?.into_iter().filter(|f| !f.part_of.is_empty()).map(|f| (f.path, f.part_of)).collect();
    let marks: HashMap<_, _> =
        store.irrelevant()?.into_iter().map(|i| ((i.project, i.ecosystem, i.package, i.advisory), i.reason)).collect();
    let mut marked = Vec::new();
    let (deleted, mut found) = (deleted(store)?, store.findings(project)?);
    let late: HashMap<_, _> = match deleted.values().min() {
        Some(first) => store
            .query("SELECT eco, package, version, advisory, at FROM alert WHERE at >= ?", [first], |r| {
                Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?), r.get(4)?))
            })?
            .into_iter()
            .collect::<HashMap<(String, String, String, String), i64>>(),
        None => HashMap::new(),
    };
    found.retain_mut(|f| {
        if f.malware {
            return true;
        }
        let known = !f.projects.is_empty();
        // When it was first reported, under whichever name that was.
        let reported = (!late.is_empty())
            .then(|| f.ids.iter().filter_map(|a| late.get(&(f.ecosystem.into(), f.package.clone(), f.version.clone(), a.clone()))).min())
            .flatten();
        f.projects.retain(|p| deleted.get(p).is_none_or(|since| reported.is_some_and(|at| at >= since)));
        if !marks.is_empty() {
            for p in std::mem::take(&mut f.projects) {
                let mark = [Some(&p), owners.get(&p)].into_iter().flatten().find_map(|from| {
                    f.ids.iter().find_map(|a| marks.get_key_value(&(from.clone(), f.ecosystem.into(), f.package.clone(), a.clone())))
                });
                match mark {
                    Some((key, reason)) => marked.push(Marked {
                        finding: Finding { projects: vec![p], ..f.clone() },
                        reason: reason.clone(),
                        from: key.0.clone(),
                    }),
                    None => f.projects.push(p),
                }
            }
        }
        !f.only_cached && !(known && f.projects.is_empty())
    });
    Ok((found, marked))
}

/// Finds out what folders belong to that nothing is known about yet: worktrees, and scratch folders that name their
/// project or lie next to one that is known.
fn find_owners(store: &Store) -> Result<(), Error> {
    let new = store.query("SELECT project FROM (SELECT DISTINCT project FROM used UNION SELECT project FROM held) WHERE project != '' AND project NOT IN (SELECT path FROM folder WHERE kind != '')", [], |r| r.get::<_, String>(0))?;
    let known = if new.iter().any(|p| process::is_temporary(Path::new(p))) { store.folders()? } else { Vec::new() };
    for path in &new {
        let folder = Path::new(path);
        if let Some(main) = process::worktree(folder) {
            store.link_folder(path, &main.to_string_lossy(), "worktree")?;
        } else if process::is_temporary(folder) {
            let named = || {
                new.iter()
                    .filter(|p| !process::is_temporary(Path::new(p)))
                    .find(|p| folder.iter().any(|part| part == process::folder_name(p).as_str()))
            };
            let beside = || {
                let root = process::scratch_root(folder)?;
                known
                    .iter()
                    .find(|f| !f.part_of.is_empty() && f.kind != "worktree" && Path::new(&f.path).starts_with(&root))
                    .map(|f| &f.part_of)
            };
            if let Some(owner) = named().or_else(beside) {
                store.link_folder(path, owner, "scratch")?;
            }
        }
    }
    Ok(())
}

/// What the app found in the cache of a tool.
fn downloads(store: &Store, ecosystem: &str, files: Vec<Download>, now: i64) -> Result<(), Error> {
    let eco = by_id(ecosystem).filter(|e| e.outside().is_some()).ok_or("unknown ecosystem")?;
    let fits = |s: &str| !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control);
    let found: Vec<_> = files
        .into_iter()
        .take(2000)
        .map(|f| Download { package: eco.normalize(&f.package), sha256: f.sha256.to_ascii_lowercase(), ..f })
        .filter(|f| {
            eco.is_outside(&f.package)
                && fits(&f.package)
                && fits(&f.version)
                && f.sha256.len() == 64
                && f.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .collect();
    Ok(store.found_downloads(eco, &found, now)?)
}

/// Downloads that are not what their source lists, found so since this moment.
fn differing(store: &Store, since: i64) -> Result<Vec<Value>, Error> {
    Ok(store.differing(since)?.into_iter().map(|(ecosystem, package, version)| json!({ "name": by_id(&ecosystem).map(|e| e.name()), "ecosystem": ecosystem, "package": package, "version": version })).collect())
}

/// The versions that lockfiles say something new about.
fn stamps(store: &Store, ecosystem: &str, found: Vec<Stamped>, now: i64) -> Result<(), Error> {
    let eco = by_id(ecosystem).ok_or("unknown ecosystem")?;
    let fits = |s: &str, most: usize| !s.is_empty() && s.len() <= most && !s.chars().any(char::is_control);
    let found: Vec<_> = found
        .into_iter()
        .take(50_000)
        .map(|s| Stamped { package: eco.normalize(&s.package), ..s })
        .filter(|s| {
            fits(&s.project, 4096)
                && fits(&s.package, 200)
                && fits(&s.version, 64)
                && eco.is_version(&s.version)
                && fits(&s.stands_for, 128)
        })
        .collect();
    Ok(store.remember_stamps(eco, &found, now)?)
}

/// Versions that wait for a person because they stand for something else now, found so since this moment.
fn moved(store: &Store, since: i64) -> Result<Vec<Value>, Error> {
    let news = |m: &Moved| m.open() && m.sights.iter().skip(1).any(|s| s.fine.is_none() && s.seen > since);
    Ok(store
        .moved(None)?
        .iter()
        .filter(|m| news(m))
        .map(|m| json!({ "name": name(&m.ecosystem), "ecosystem": m.ecosystem, "package": m.package, "version": m.version }))
        .collect())
}

/// Only what a person has to know at once: something they asked for was refused, or turned out bad later.
fn notices(store: &Store, since: i64, now: i64) -> Result<Value, Error> {
    // A download that is kept open is named for as long as it is, so that no notification is lost to a moment in between.
    let waiting: Vec<_> =
        pending(store, now)?.into_iter().filter(|w| w.asked && !w.quiet && (w.at > since || w.held_until.is_some())).collect();
    // Malware and changed files every time. The other refusals once a day each, as a build may ask again and again.
    let bad = store.query(
        "SELECT eco, package, version, project, result, MAX(at) FROM event e WHERE at > ?1 AND (result IN ('malware','bad-signature')
         OR result IN ('vulnerable','insecure','denied') AND NOT EXISTS(SELECT 1 FROM event o WHERE o.at > e.at - 86400 AND o.at <= ?1
           AND o.eco=e.eco AND o.package=e.package AND o.version=e.version AND o.result=e.result)) GROUP BY 1,2,3",
        [since],
        |r| Ok(json!({ "ecosystem": r.get::<_, String>(0)?, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "project": r.get::<_, String>(3)?, "reason": r.get::<_, String>(4)? })),
    )?;
    // Nothing about what only archived projects use, unless it is malware, which may have run already.
    let alerts = store.query(
        &format!(
            "SELECT eco, package, version, advisory, malware FROM alert a WHERE at > ?1 AND done = 0 AND (malware
             OR EXISTS(SELECT 1 FROM used u WHERE u.eco=a.eco AND u.package=a.package AND u.version=a.version AND u.project NOT IN {ARCHIVED} AND u.project != '')
             OR NOT EXISTS(SELECT 1 FROM used u WHERE u.eco=a.eco AND u.package=a.package AND u.version=a.version AND u.project != ''))"
        ),
        [since],
        |r| Ok(json!({ "ecosystem": r.get::<_, String>(0)?, "package": r.get::<_, String>(1)?, "version": r.get::<_, String>(2)?, "advisory": r.get::<_, String>(3)?, "malware": r.get::<_, bool>(4)? })),
    )?;
    let mut alerts = alerts;
    addons::describe(store, &mut alerts)?;
    Ok(
        json!({ "now": now, "waiting": waiting, "blocked": bad, "alerts": alerts, "news": alerts::since(store, since, now)?, "differing": differing(store, since)?, "moved": moved(store, since)?, "protection": control::protection(store)?, "off": store.policy().off,
        "paused_until": paused_until(store, now)?,
        "changed_outside": store.changed_outside()?.is_some_and(|t| t > since),
        // Not if a person turned it off here.
        "protection_lost": !store.policy().off && store.state(STATE)?.as_deref().and_then(|s| s.strip_prefix("off ")?.parse::<i64>().ok()).is_some_and(|t| t > since),
        "containers_lost": store.state(crate::containers::LOST)?.and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| t > since),
        "confirmation_reset": store.state(RESET)?.and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| t > since) }),
    )
}

/// The same as [`concerns`], for a group of rows of `used`.
const CONCERNS: &str = concat!(
    "(SUM(project != '' AND project NOT IN (SELECT path FROM folder WHERE archived != 0 OR part_of IN (SELECT path FROM folder WHERE archived != 0))) > 0",
    " OR SUM(project != '') = 0)"
);

/// At most this many rows are shown. The search finds the rest.
const ROWS: usize = 200;

/// Whether something that these projects use is still of interest: it is not only used by archived ones. What no project
/// is known to use stays.
fn concerns(projects: &[String], aside: &std::collections::HashSet<String>) -> bool {
    aside.is_empty() || projects.iter().all(String::is_empty) || projects.iter().any(|p| !p.is_empty() && !aside.contains(p))
}

/// What the list of packages is asked for.
struct Ask<'a> {
    search: &'a str,
    eco: Option<&'a str>,
    project: Option<&'a str>,
    state: &'a str,
    archived: bool,
}

fn packages(store: &Store, ask: &Ask, now: i64) -> Result<Value, Error> {
    let &Ask { search, eco, project, state, archived } = ask;
    // A chosen project is shown, archived or not.
    let everything = archived || project.is_some();
    let aside = if everything { Default::default() } else { store.archived()? };
    let fits = |id: &str, package: &str, projects: &[String]| {
        let s = search.to_lowercase();
        eco.is_none_or(|e| e == id)
            && project.is_none_or(|p| projects.iter().any(|q| q == p))
            && concerns(projects, &aside)
            && (package.to_lowercase().contains(&s) || projects.iter().any(|p| p.to_lowercase().contains(&s)))
    };
    let mut rows = Vec::new();
    if state == "all" || state == "problem" {
        // One row per version, with its most urgent problem, which comes first, and its highest rating.
        let mut seen: HashMap<(&str, &str, &str), (usize, Severity)> = HashMap::new();
        let findings = findings(store, None)?;
        // Malware may have run already, wherever that was.
        for f in findings
            .iter()
            .filter(|f| if f.malware { fits(f.ecosystem, &f.package, &[]) } else { fits(f.ecosystem, &f.package, &f.projects) })
        {
            if let Some((row, worst)) = seen.get_mut(&(f.ecosystem, f.package.as_str(), f.version.as_str())) {
                let row: &mut Value = &mut rows[*row];
                row["problems"] = (row["problems"].as_i64().unwrap_or(1) + 1).into();
                // An exploited one comes first, even when another is rated worse.
                if f.severity > *worst {
                    *worst = f.severity;
                    row["severity"] = json!(f.severity);
                }
                continue;
            }
            let eco = by_id(f.ecosystem).ok_or("unknown ecosystem")?;
            seen.insert((f.ecosystem, &f.package, &f.version), (rows.len(), f.severity));
            rows.push(json!({ "ecosystem": f.ecosystem, "name": eco.name(), "package": f.package, "version": f.version, "projects": f.projects, "state": "problem", "problems": 1,
                "malware": f.malware, "exploited": f.exploited, "severity": f.severity, "fixed_in": update_to(eco, &store.advisories(eco, &f.package)?, &f.version) }));
        }
    }
    if state == "waiting" {
        for w in store.waiting(now)?.iter().filter(|w| fits(w.ecosystem, &w.package, std::slice::from_ref(&w.project))) {
            rows.push(json!({ "ecosystem": w.ecosystem, "name": name(w.ecosystem), "package": w.package, "version": w.version, "projects": [w.project], "state": "waiting", "allowed_at": w.allowed_at, "why": w.why }));
        }
    }
    if state == "blocked" {
        let blocked = store.query(
            "SELECT eco, package, version, json_group_array(DISTINCT project), result, MAX(at) FROM event WHERE result IN ('malware','bad-signature','vulnerable','insecure','denied') GROUP BY 1,2,3 ORDER BY 6 DESC LIMIT 500",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)),
        )?;
        for (id, package, version, projects, reason) in blocked {
            let projects: Vec<String> = serde_json::from_str(&projects)?;
            if fits(&id, &package, &projects) {
                rows.push(json!({ "ecosystem": id, "name": name(&id), "package": package, "version": version, "projects": projects, "state": "blocked", "reason": reason }));
            }
        }
    }
    let moved: Vec<_> = store.moved(None)?.into_iter().filter(Moved::open).collect();
    let mut total = rows.len();
    if state == "all" {
        // Before what is fine, so that a long list does not cut a moved version off.
        for m in &moved {
            let mut projects: Vec<String> = m.sights.iter().flat_map(|s| s.projects.clone()).collect();
            projects.sort_unstable();
            projects.dedup();
            let listed = |r: &Value| r["ecosystem"] == m.ecosystem && r["package"] == m.package && r["version"] == m.version;
            if fits(&m.ecosystem, &m.package, &projects) && !rows.iter().any(listed) {
                rows.push(json!({ "ecosystem": m.ecosystem, "name": name(&m.ecosystem), "package": m.package, "version": m.version, "projects": projects, "state": "ok" }));
            }
        }
        let known: std::collections::HashSet<String> =
            rows.iter().map(|r| format!("{} {} {}", r["ecosystem"], r["package"], r["version"])).collect();
        let used = store.query(
            &format!(
                "SELECT eco, package, version, json_group_array(project), MAX(last), COUNT(*) OVER () FROM used
                 WHERE gone = 0 AND (?1 IS NULL OR eco = ?1) AND (?4 IS NULL OR project = ?4) AND (package LIKE ?2 ESCAPE '\\' OR project LIKE ?2 ESCAPE '\\') GROUP BY 1,2,3
                 HAVING ?5 OR {CONCERNS} ORDER BY 5 DESC LIMIT ?3"
            ),
            (eco, format!("%{}%", search.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")), (ROWS + known.len()) as i64, project, everything),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(5)?)),
        )?;
        total = used.first().map_or(0, |u| u.4 as usize).max(total);
        for (id, package, version, projects, _) in used {
            if !known.contains(&format!("{} {} {}", json!(id), json!(package), json!(version))) {
                let projects: Vec<String> = serde_json::from_str(&projects)?;
                rows.push(json!({ "ecosystem": id, "name": name(&id), "package": package, "version": version, "projects": projects, "state": "ok" }));
            }
        }
    }
    rows.truncate(ROWS);
    // Who uses something is told without the projects that are set aside.
    for row in &mut rows {
        if let Some(projects) = row["projects"].as_array_mut() {
            projects.retain(|p| p.as_str().is_none_or(|p| !aside.contains(p)));
        }
    }
    for row in &mut rows {
        let text = |k: &str| row[k].as_str().unwrap_or_default().to_owned();
        let (eco, package, version) = (text("ecosystem"), text("package"), text("version"));
        let Some(eco) = by_id(&eco) else { continue };
        if eco.outside().is_some() && eco.is_outside(&package) {
            row["check"] = json!(store.compared(eco, &package, &version)?);
        }
        if !eco.is_version(&version) {
            row["unversioned"] = true.into();
        }
        if moved.iter().any(|m| m.ecosystem == eco.id() && m.package == package && m.version == version) {
            row["moved"] = true.into();
        }
    }
    let count = |sql: &str| store.query(sql, [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)));
    let used: HashMap<String, i64> = store
        .query(
            &format!("SELECT eco, COUNT(*) FROM (SELECT eco FROM used WHERE gone = 0 GROUP BY eco, package, version HAVING ?1 OR {CONCERNS}) GROUP BY 1"),
            [everything],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )?
        .into_iter()
        .collect();
    let archived = store.archived()?;
    let projects =
        count("SELECT project, COUNT(*) FROM used WHERE project != '' AND gone = 0 GROUP BY 1 ORDER BY MAX(last) DESC LIMIT 500")?;
    Ok(json!({ "total": total, "packages": rows,
        "ecosystems": shown(store)?.iter().map(|e| json!({ "id": e.id(), "name": e.name(), "n": used.get(e.id()).unwrap_or(&0) })).collect::<Vec<_>>(),
        "projects": projects.into_iter().map(|(path, n)| json!({ "path": path, "n": n, "archived": archived.contains(&path) })).collect::<Vec<_>>() }))
}

/// Attackers use it right now.
fn is_exploited(p: &Problem, exploited: &HashSet<String>) -> bool {
    p.names().iter().any(|name| exploited.contains(*name))
}

/// What is said about one problem. `also` are the other records about it.
fn report(eco: &dyn guardian_registry::Ecosystem, p: &Problem, fixed_in: Option<&str>, exploited: &HashSet<String>) -> Value {
    let exploited = is_exploited(p, exploited);
    let also: Vec<_> = p.ids().filter(|&id| id != p.id()).collect();
    json!({ "id": p.id(), "also": also, "summary": p.summary(), "cves": p.cves(), "malware": p.malware(), "exploited": exploited, "severity": p.severity(), "fixed_in": fixed_in, "url": eco.advisory_page(p.id()) })
}

fn details(store: &Store, eco: &str, package: &str, version: &str) -> Result<Value, Error> {
    let eco = by_id(eco).ok_or("unknown ecosystem")?;
    let package = eco.normalize(package);
    store.flush();
    let all = store.advisories(eco, &package)?;
    let update = update_to(eco, &all, version).filter(|_| !version.is_empty());
    let mut found = problems(eco, &all, version);
    let exploited = store.exploited()?;
    found.sort_by_key(|p| std::cmp::Reverse((p.malware(), is_exploited(p, &exploited), p.severity())));
    let uses = store.query(
        "SELECT project, version, MIN(first), MAX(last) FROM used WHERE eco=?1 AND package=?2 AND gone = 0 AND (?3 = '' OR version = ?3) GROUP BY 1, 2 ORDER BY 4 DESC LIMIT 50",
        (eco.id(), &package, version),
        |r| Ok(json!({ "project": r.get::<_, String>(0)?, "version": r.get::<_, String>(1)?, "first": r.get::<_, i64>(2)?, "last": r.get::<_, i64>(3)? })),
    )?;
    // A mark names the report it belongs to as it is shown here, and each project once for it.
    let mut seen = std::collections::HashSet::new();
    let marked: Vec<_> = store
        .irrelevant()?
        .into_iter()
        .filter(|i| i.ecosystem == eco.id() && i.package == package)
        .filter_map(|i| {
            let advisory = found.iter().find(|p| p.is(&i.advisory)).map_or(i.advisory.as_str(), |p| p.id()).to_owned();
            seen.insert((i.project.clone(), advisory.clone()))
                .then(|| json!({ "project": i.project, "advisory": advisory, "reason": i.reason }))
        })
        .collect();
    // What went past us can be looked at, but neither blocked nor made to wait.
    let outside = eco.is_outside(&package);
    let check =
        if outside && eco.outside().is_some() && !version.is_empty() { Some(store.compared(eco, &package, version)?) } else { None };
    let moved = store.moved(Some((eco.id(), &package, version)))?.pop().map(|m| {
        let mut seen = json!(m);
        for (i, later) in m.sights.iter().enumerate().skip(1) {
            seen["sights"][i]["compare"] = eco.changes_page(&package, &m.sights[0].stands_for, &later.stands_for).into();
        }
        seen["open"] = m.open().into();
        seen
    });
    let versioned = version.is_empty() || eco.is_version(version);
    let mut reports = Vec::new();
    for p in found.iter().take(if version.is_empty() { 50 } else { 500 }) {
        let mut said = report(eco, p, p.fixed_in(eco, version).filter(|_| !version.is_empty()).as_deref(), &exploited);
        // Only new reports have one. It was written by others, and is only for the window to show.
        for id in p.ids() {
            if let Some(text) = store.report_text(id)? {
                said["text"] = text.into();
                break;
            }
        }
        reports.push(said);
    }
    Ok(
        json!({ "ecosystem": eco.id(), "name": eco.name(), "package": package, "version": version, "outside": outside, "check": check, "moved": moved, "versioned": versioned, "not_relevant": marked, "page": eco.page(&package, version), "update_to": update, "uses": uses,
        "add_on": addons::kind(eco), "reports": reports }),
    )
}

fn advisories(store: &Store, search: &str, eco: Option<&str>) -> Result<Value, Error> {
    // One letter fits almost everything.
    if search.chars().count() < 2 {
        return Ok(json!({ "found": [], "more": false, "exploited": [] }));
    }
    // Several records can be about one problem, so more are asked for than are shown.
    let records = store.search_advisories(search, eco, 301)?;
    let cut = records.len() > 300;
    let mut packages: Vec<((String, String), Vec<String>)> = Vec::new();
    let mut at = HashMap::new();
    for (id, package, a) in records {
        let i = *at.entry((id.clone(), package.clone())).or_insert(packages.len());
        if i == packages.len() {
            packages.push(((id, package), Vec::new()));
        }
        packages[i].1.push(a.id);
    }
    let exploited = store.exploited()?;
    let mut rows = Vec::new();
    for ((id, package), matched) in packages {
        let Some(eco) = by_id(&id) else { continue };
        let used =
            store.query("SELECT DISTINCT version FROM used WHERE eco=?1 AND package=?2", (&id, &package), |r| r.get::<_, String>(0))?;
        let all = store.advisories(eco, &package)?;
        for p in problems(eco, &all, "").iter().filter(|p| p.ids().any(|id| matched.iter().any(|m| m == id))) {
            let mut row = report(eco, p, None, &exploited);
            row["ecosystem"] = id.clone().into();
            row["name"] = eco.name().into();
            row["package"] = package.clone().into();
            row["affected"] = used.iter().filter(|v| p.affects(eco, v)).cloned().collect::<Vec<_>>().into();
            row["used"] = (!used.is_empty()).into();
            rows.push(row);
        }
        if rows.len() > 100 {
            break;
        }
    }
    let more = cut || rows.len() > 100;
    rows.truncate(100);
    // Most of the list is about no package, so it has no row above. It has no ecosystem to choose either.
    let shown: HashSet<&str> = rows.iter().filter_map(|r| r["cves"].as_array()).flatten().filter_map(Value::as_str).collect();
    let others: Vec<_> = if eco.is_some() { Vec::new() } else { store.search_exploited(search, 50)? }
        .into_iter()
        .filter(|e| !shown.contains(e.cve.as_str()))
        .map(|e| json!({ "url": exploited::page(&e.cve), "cve": e.cve, "added": e.added, "vendor": e.vendor, "product": e.product, "name": e.name }))
        .collect();
    Ok(json!({ "found": rows, "more": more, "exploited": others }))
}

fn projects(store: &Store) -> Result<Value, Error> {
    let ((findings, marked), deleted, keep) = (judged(store, None)?, deleted(store)?, keep_deleted(store)? * DAY);
    let rows = store.query("SELECT project, json_group_array(DISTINCT eco), COUNT(*), MAX(last) FROM used WHERE project != '' AND gone = 0 GROUP BY 1 ORDER BY 4 DESC LIMIT 2000", [], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
    })?;
    let moved: Vec<_> = store.moved(None)?.into_iter().filter(Moved::open).collect();
    let archived = store.archived()?;
    let mut projects = Vec::new();
    for (path, ecos, packages, last) in rows {
        let ecos: Vec<String> = serde_json::from_str(&ecos)?;
        let problems: Vec<_> = findings.iter().filter(|f| f.projects.contains(&path)).collect();
        let marked: Vec<_> = marked.iter().filter(|m| m.finding.projects.contains(&path)).collect();
        let moved: Vec<_> = moved
            .iter()
            .filter(|m| m.sights.iter().any(|s| s.projects.contains(&path)))
            .map(|m| json!({ "ecosystem": m.ecosystem, "name": name(&m.ecosystem), "package": m.package, "version": m.version }))
            .collect();
        let add_on = addons::of(&ecos);
        let packages = match add_on {
            Some(_) => addons::count(store, &path)?,
            None => packages,
        };
        projects.push(json!({ "path": path, "add_on": add_on, "archived": archived.contains(&path), "moved": moved, "not_relevant": marked, "gone": deleted.contains_key(&path), "kept_until": deleted.get(&path).map(|since| since + keep), "ecosystems": ecos.iter().map(|e| name(e)).collect::<Vec<_>>(), "packages": packages, "last": last, "problems": problems }));
    }
    Ok(json!({ "projects": projects }))
}

fn statistics(store: &Store, days: i64, now: i64) -> Result<Value, Error> {
    store.flush();
    let since = now - days * DAY;
    // A year is shown by month.
    let (form, step) = if days > 90 { ("%Y-%m", "month") } else { ("%Y-%m-%d", "day") };
    // Counted per quarter of an hour first, which is cheap. The local date is only worked out for those, not for every event.
    // Nobody lives in a time zone that does not change on a quarter of an hour.
    let series = store.query(
        "SELECT strftime(?2, b * 900, 'unixepoch', 'localtime') AS day, eco, kind, SUM(n), SUM(bytes) FROM
           (SELECT at / 900 AS b, eco, CASE WHEN result IN ('ok','warn') THEN 'checked' WHEN result IN ('too-new','unknown-date','unsigned','other-signer') THEN 'waited' ELSE 'blocked' END AS kind, COUNT(*) AS n, SUM(bytes) AS bytes
            FROM event WHERE at > ?1 AND result != 'untrusted' GROUP BY 1, 2, 3)
         GROUP BY 1, 2, 3 ORDER BY 1",
        (since, form),
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
    )?;
    // What was checked, and how much it was, is the same as what the series says. It is not read a second time.
    let (mut checked, mut bytes): (HashMap<String, i64>, HashMap<String, i64>) = (HashMap::new(), HashMap::new());
    for (_, eco, kind, n, size) in &series {
        if kind == "checked" {
            *checked.entry(eco.clone()).or_default() += n;
            *bytes.entry(eco.clone()).or_default() += size;
        }
    }
    let series: Vec<Value> = series
        .into_iter()
        .map(|(at, eco, kind, n, size)| json!({ "at": at, "ecosystem": eco, "kind": kind, "n": n, "bytes": size }))
        .collect();
    let count = |sql: &str| -> Result<HashMap<String, i64>, Error> {
        Ok(store.query(sql, [since], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect())
    };
    let first = count(
        "SELECT eco, COUNT(*) FROM (SELECT eco FROM used GROUP BY eco, package, version HAVING MIN(first) > ?1 AND MAX(count) > 0) GROUP BY 1",
    )?;
    let held = count("SELECT eco, COUNT(*) FROM (SELECT DISTINCT eco, package, version FROM held WHERE first > ?1) GROUP BY 1")?;
    let malware = count(
        "SELECT eco, COUNT(*) FROM (SELECT DISTINCT eco, package, version FROM event WHERE at > ?1 AND result = 'malware') GROUP BY 1",
    )?;
    let mut problems: HashMap<&str, std::collections::HashSet<(String, String)>> = HashMap::new();
    for f in findings(store, None)? {
        problems.entry(f.ecosystem).or_default().insert((f.package, f.version));
    }
    let of = |m: &HashMap<String, i64>, id: &str| *m.get(id).unwrap_or(&0);
    let ecosystems: Vec<Value> = shown(store)?
        .iter()
        .filter(|e| e.passes_through())
        .map(|e| {
            let id = e.id();
            json!({ "id": id, "name": e.name(), "checked": of(&checked, id), "bytes": of(&bytes, id), "first": of(&first, id), "held": of(&held, id), "malware": of(&malware, id), "problems": problems.get(id).map_or(0, |p| p.len()) })
        })
        .collect();
    let busiest = store.query(
        "SELECT project, COUNT(*), SUM(bytes) FROM event WHERE at > ?1 AND project != '' AND result IN ('ok','warn') GROUP BY 1 ORDER BY 2 DESC LIMIT 6",
        [since],
        |r| Ok(json!({ "project": r.get::<_, String>(0)?, "n": r.get::<_, i64>(1)?, "bytes": r.get::<_, i64>(2)? })),
    )?;
    Ok(
        json!({ "now": now, "step": step, "series": series, "ecosystems": ecosystems, "projects": busiest, "traffic": traffic(store, since)? }),
    )
}

/// How much came through, and how much of that had come before, which a cache that lasts could have saved.
fn traffic(store: &Store, since: i64) -> Result<Value, Error> {
    // One row for each file that came through whole, or in parts, which all count as one. Read once, and added up here.
    struct File {
        key: (String, String, String, String),
        n: i64,
        total: i64,
        again: i64,
    }
    let (mut total, mut first, mut again) = (0, None::<i64>, 0);
    let mut files = Vec::new();
    for (key, n, sum, most, at) in store.query(
        "SELECT eco, package, version, file, COUNT(*), SUM(bytes), MAX(bytes), MIN(at) FROM event
         WHERE at > ?1 AND bytes > 0 AND result IN ('ok','warn') GROUP BY 1,2,3,4",
        [since],
        |r| {
            Ok((
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?),
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
            ))
        },
    )? {
        total += sum;
        first = Some(first.map_or(at, |f| f.min(at)));
        // Only a file with a name can be told from others of its version.
        if !key.3.is_empty() {
            again += sum - most;
            if n > 1 {
                files.push(File { key, n, total: sum, again: sum - most });
            }
        }
    }
    files.sort_by(|a, b| b.again.cmp(&a.again).then_with(|| a.key.cmp(&b.key)));
    files.truncate(10);
    // Who asked for the ten, in one more look.
    let mut projects: HashMap<(String, String, String, String), std::collections::BTreeSet<String>> = HashMap::new();
    if !files.is_empty() {
        let names: Vec<&str> = files.iter().map(|f| f.key.3.as_str()).collect();
        let marks = vec!["?"; names.len()].join(",");
        // A number written into the text cannot be anything else.
        for (key, project) in store.query_words(
            &format!(
                "SELECT eco, package, version, file, project FROM event
                 WHERE at > {since} AND bytes > 0 AND result IN ('ok','warn') AND project != '' AND file IN ({marks})"
            ),
            &names,
            |r| Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?), r.get::<_, String>(4)?)),
        )? {
            projects.entry(key).or_default().insert(project);
        }
    }
    let repeated: Vec<Value> = files
        .iter()
        .map(|f| {
            let (eco, package, version, file) = &f.key;
            json!({ "ecosystem": eco, "name": name(eco), "package": package, "version": version, "file": file, "n": f.n, "bytes": f.total,
                "projects": projects.get(&f.key).map(|p| p.iter().collect::<Vec<_>>()).unwrap_or_default() })
        })
        .collect();
    Ok(json!({ "total": total, "again": again, "since": first, "repeated": repeated }))
}

pub fn history(store: &Store, since: i64) -> Result<Value, Error> {
    let (entries, broken) = store.history(since)?;
    Ok(json!({ "now": now(), "entries": entries, "changed_at": broken }))
}

/// Settings that every ecosystem has one of, such as `signed:npm`.
fn known(key: &str) -> bool {
    let Some((what, eco)) = key.split_once(':').and_then(|(w, e)| Some((w, by_id(e)?))) else { return false };
    (what == "wait" && !eco.waits()) || (what == "signed" && eco.signed_by().is_some()) || what == "direct"
}

fn settings(store: &Store, now: i64) -> Result<Value, Error> {
    let pattern = |t: &Trust| json!({ "ecosystem": t.eco, "name": name(&t.eco), "pattern": t.pattern });
    let policy = store.policy();
    let kinds = shown(store)?;
    let once = store.once()?;
    let approvals: Vec<Value> = store
        .approvals(now)?
        .into_iter()
        .map(|(id, a)| json!({ "id": id, "ecosystem": a.eco, "name": a.eco.as_deref().map(name), "package": a.package, "version": a.version, "expires": a.expires, "once": once.contains(&id), "old_enough_at": a.old_enough_at(policy.min_age).filter(|at| *at > now) }))
        .collect();
    Ok(json!({
        "min_age": policy.min_age / DAY,
        "block_critical": policy.block_critical,
        "block_high": policy.block_high,
        "off": policy.off,
        "require_https": policy.require_https,
        "require_pinned": store.requires_pinned()?,
        // Only where publishers sign with keys of their own, and someone insists on that, does it change anything.
        "old_signatures": kinds.iter().any(|e| e.signed_by().is_some() && e.signing_keys().is_empty() && policy.looks_at_signatures(e.id())).then_some(policy.old_signatures),
        "signed": kinds.iter().filter_map(|e| Some((e, e.signed_by()?))).map(|(e, by)| json!({ "ecosystem": e.id(), "name": e.name(), "text": by, "on": policy.signed.iter().any(|s| s == e.id()) })).collect::<Vec<_>>(),
        "waits": kinds.iter().filter(|e| e.passes_through()).map(|e| json!({ "ecosystem": e.id(), "name": e.name(), "on": !policy.hasty.iter().any(|h| h == e.id()), "usual": e.waits() })).collect::<Vec<_>>(),
        // Only has an effect while tools ask the server on this Mac: their own connections to these registries are closed,
        // unless a person lets them through. `served` tells whether that server has a place for the kind.
        "direct": kinds.iter().filter(|e| e.passes_through()).map(|e| json!({ "ecosystem": e.id(), "name": e.name(), "on": policy.direct.iter().any(|d| d == e.id()), "served": !e.mounts().is_empty() })).collect::<Vec<_>>(),
        "detailed_log": store.setting(DETAILED)?.is_some_and(|v| v != 0),
        "pin": pin::is_set(store)?,
        "fingerprints": store.state(FINGERPRINTS)?.filter(|f| !f.is_empty()),
        "interval": store.setting(INTERVAL)?.unwrap_or(3600),
        "keep_deleted": keep_deleted(store)?,
        "hold_minutes": store.setting(MINUTES)?.unwrap_or(0),
        "advisories_checked": store.state("osv_checked")?.and_then(|t| t.parse::<i64>().ok()),
        "trusted": policy.trusted.iter().map(pattern).collect::<Vec<_>>(),
        "denied": policy.denied.iter().map(pattern).collect::<Vec<_>>(),
        "unsigned": policy.unsigned.iter().map(pattern).collect::<Vec<_>>(),
        "approvals": approvals,
        "registries": kinds.iter().flat_map(|e| e.registries().iter().map(|r| json!({ "ecosystem": e.id(), "name": r.name, "host": r.hosts[0] }))).collect::<Vec<_>>(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Why a version was refused and what to use instead, for agents.
pub fn explain(store: &Store, eco: &str, package: &str, version: &str) -> Result<Value, Error> {
    let now = now();
    let eco = by_id(eco).ok_or("unknown ecosystem")?;
    let package = eco.normalize(package);
    store.flush();
    let last = store
        .query(
            "SELECT result, detail, at FROM event WHERE eco=?1 AND package=?2 AND version=?3 ORDER BY id DESC LIMIT 1",
            (eco.id(), &package, version),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
        )?
        .pop();
    let waiting = store.waiting(now)?.into_iter().find(|w| w.ecosystem == eco.id() && w.package == package && w.version == version);
    let older = store.query(
        "SELECT version FROM used WHERE eco=?1 AND package=?2 AND version != ?3 GROUP BY 1 ORDER BY MAX(last) DESC LIMIT 20",
        (eco.id(), &package, version),
        |r| r.get::<_, String>(0),
    )?;
    let bad = store.advisories(eco, &package)?;
    // By the same name as everywhere else, whichever record the decision happened to meet.
    let named = |id: &str| problems(eco, &bad, version).iter().find(|p| p.is(id)).map_or(id, |p| p.id()).to_owned();
    let safe = older.into_iter().filter(|v| !bad.iter().any(|a| a.affects(eco, v))).max_by(|a, b| eco.compare(a, b));
    if let Some(add_on) = eco.add_on() {
        let text = addons::explain(store, eco, add_on, &package, version)?;
        return Ok(json!({ "explanation": text, "allowed_at": null, "used_before_and_fine": safe }));
    }
    if !eco.passes_through() {
        let moved = store.moved(Some((eco.id(), &package, version)))?.iter().any(Moved::open);
        let text = if moved {
            "This version stands for different commits in different lockfiles. Do not update to it until its authors explain that, and tell the person."
        } else {
            "These packages do not pass through Guardian Shield, so nothing of them is blocked or made to wait. Ask for the known problems of the project."
        };
        return Ok(json!({ "explanation": text, "allowed_at": null, "used_before_and_fine": safe }));
    }
    let text = match (&waiting, &last) {
        (Some(w), _) if w.why == "other-signer" => {
            Reason::OtherSigner { key: last.map(|l| l.1).unwrap_or_default() }.explain(eco.name(), &package, version, now)
        }
        (Some(w), _) if !w.why.is_empty() => Reason::Unsigned.explain(eco.name(), &package, version, now),
        (Some(w), _) => match w.published {
            Some(published) => {
                Reason::TooNew { published, allowed_at: w.allowed_at.unwrap_or(now) }.explain(eco.name(), &package, version, now)
            }
            None => Reason::UnknownDate.explain(eco.name(), &package, version, now),
        },
        (None, Some((result, detail, _))) => match result.as_str() {
            "ok" | "warn" => "This version was downloaded. It is not blocked.".into(),
            "malware" => Reason::Malware { advisory: named(detail) }.explain(eco.name(), &package, version, now),
            "vulnerable" => Reason::Vulnerable { advisory: named(detail) }.explain(eco.name(), &package, version, now),
            "bad-signature" => Reason::BadSignature.explain(eco.name(), &package, version, now),
            "denied" => Reason::Denied.explain(eco.name(), &package, version, now),
            "insecure" => Reason::Insecure.explain(eco.name(), &package, version, now),
            _ => "This version waited before. It is allowed now, so run the install again.".into(),
        },
        (None, None) => "Nobody asked for this version yet, so there is no decision about it.".into(),
    };
    // Without a known date, only a decision of a person lets it through. A tool with a wait of its own may still refuse it.
    let early = waiting.is_none() && !store.policy().evaluate(eco, &package, version, Date::Unknown, &bad, now).is_block();
    Ok(
        json!({ "explanation": text, "allowed_at": waiting.and_then(|w| w.allowed_at), "allowed_early": early, "used_before_and_fine": safe }),
    )
}

mod addons;
mod alerts;
mod feed;
pub mod revoke;
pub use addons::{Wanted, asked_about};
#[cfg(test)]
mod same;
#[cfg(test)]
mod timings;
#[cfg(test)]
mod tests {
    use super::*;
    use guardian_core::store::{Event, HELD};

    /// A folder that exists, since problems in deleted ones do not count.
    static SHOP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let dir = std::env::temp_dir().join("guardian-shield-test/shop");
        std::fs::create_dir_all(&dir).unwrap();
        dir.display().to_string()
    });

    fn event(package: &str, version: &str, result: &'static str, published: Option<i64>) -> Event {
        Event {
            at: now() - 60,
            eco: "npm",
            package: package.into(),
            version: version.into(),
            result,
            project: SHOP.clone(),
            tool: "npm".into(),
            published,
            ..Default::default()
        }
    }

    #[test]
    fn a_held_download_is_told_about_for_as_long_as_it_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        store.record(event("a", "1.0.0", "too-new", Some(now() - DAY)));
        // Asked after everything that was recorded.
        let named = || notices(&store, now() + 10, now()).unwrap()["waiting"].as_array().unwrap().len();
        assert_eq!(named(), 0);
        store.holds().listening(true, now());
        let _hold = store.holds().begin("npm", "a", "1.0.0", 1, now()).unwrap();
        assert_eq!(named(), 1);
    }

    #[test]
    fn a_pin_is_checked_with_the_command_and_not_before() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let ask = |c: &Value| agreed(&store, || Ok(json!([{ "id": 1, "status": "checked" }])), c).map_err(|e| e.to_string());
        let with = |c: &Value, more: Value| {
            let mut c = c.clone();
            c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            c
        };
        let looser = [
            json!({ "command": "protection", "on": false }),
            json!({ "command": "allow", "ecosystem": "npm", "package": "a", "version": "1" }),
            json!({ "command": "set", "key": "min_age", "value": 0 }),
            json!({ "command": "cover-repositories", "ids": [] }),
            json!({ "command": "confirm-with", "fingerprints": null, "pin": null }),
        ];
        for c in &looser {
            assert_eq!(ask(c), Err("not-confirmed".into()), "{c}");
            assert_eq!(ask(&with(c, json!({ "confirmed": "a fingerprint" }))), Ok("a person, with a fingerprint".into()));
        }
        pin::set(&store, Some("482913"), "").unwrap();
        for c in &looser {
            // Saying so is no longer enough.
            assert_eq!(ask(&with(c, json!({ "confirmed": "the PIN" }))), Err("pin-needed".into()), "{c}");
            assert_eq!(ask(&with(c, json!({ "confirmed": "the PIN", "proof": "111222" }))), Err("pin-wrong 4".into()));
            assert_eq!(ask(&with(c, json!({ "proof": "482913" }))), Ok("a person, with the PIN".into()));
        }
        for c in [
            json!({ "command": "overview" }),
            json!({ "command": "protection", "on": true }),
            json!({ "command": "check-pin", "pin": "1" }),
            json!({ "command": "set", "key": "min_age", "value": 90 * DAY }),
        ] {
            assert_eq!(ask(&c), Ok("the app".into()), "{c}");
        }
    }

    #[test]
    fn only_kinds_that_were_seen_are_shown_and_repeated_files_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let ids = |v: &Value| v.as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(&run(json!({ "command": "overview" }))["lanes"]), ["maven", "npm"], "a new Mac");
        let file = |file: &str, bytes: i64| Event { eco: "cargo", file: file.into(), bytes, ..event("a", "1.0.0", "ok", None) };
        // The last one was a part of a file.
        for e in [file("a.crate", 100), file("a.crate", 100), file("a.crate", 100), file("b.crate", 7), file("", 5), file("", 5)] {
            store.record(e);
        }
        let s = run(json!({ "command": "statistics", "days": 7 }));
        assert_eq!(ids(&s["ecosystems"]), ["cargo"]);
        assert_eq!((&s["traffic"]["total"], &s["traffic"]["again"], &s["ecosystems"][0]["bytes"]), (&json!(317), &json!(200), &json!(317)));
        let r = s["traffic"]["repeated"].as_array().unwrap();
        assert_eq!(
            (r.len(), &r[0]["file"], &r[0]["n"], &r[0]["bytes"], &r[0]["projects"]),
            (1, &json!("a.crate"), &json!(3), &json!(300), &json!([*SHOP]))
        );
        assert_eq!(run(json!({ "command": "overview" }))["bytes"], json!(317));
    }

    #[test]
    fn a_person_sees_which_kinds_may_download_directly_and_which_the_server_has() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let direct = || run(json!({ "command": "settings" }))["direct"].clone();
        let kind = |id: &str| direct().as_array().unwrap().iter().find(|d| d["ecosystem"] == id).unwrap().clone();
        assert_eq!((&kind("npm")["on"], &kind("npm")["served"]), (&json!(false), &json!(true)), "closed unless a person lets it through");
        run(json!({ "command": "set", "key": "direct:npm", "value": 1 }));
        assert_eq!(kind("npm")["on"], true);
        assert_eq!(kind("maven")["on"], false);
        run(json!({ "command": "set", "key": "direct:npm", "value": 0 }));
        assert_eq!(kind("npm")["on"], false);
        assert!(
            direct().as_array().unwrap().iter().all(|d| d["ecosystem"] != "swift"),
            "what never passes through us has no connection to close"
        );
    }

    #[test]
    fn a_refused_certificate_is_forgotten_once_the_program_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let refused = |ago: i64, eco: &'static str, tool: &str| Event {
            at: now() - ago,
            eco,
            result: "untrusted",
            detail: "registry.example".into(),
            project: SHOP.clone(),
            tool: tool.into(),
            ..Default::default()
        };
        let tools = || {
            let o = answer(&store, serde_json::from_value(json!({ "command": "overview" })).unwrap()).unwrap();
            o["not_set_up"].as_array().unwrap().iter().map(|t| t["tool"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        // The download of `event` is by npm, a minute ago.
        for e in
            [refused(2 * DAY, "maven", "gradle"), refused(90, "npm", "npm"), refused(90, "maven", "npm"), event("a", "1.0.0", "ok", None)]
        {
            store.record(e);
        }
        assert_eq!(tools(), ["npm"], "only the one for Maven: the other works now, and Gradle's was long ago");
        store.record(refused(10, "npm", "npm"));
        assert_eq!(tools(), ["npm", "npm"], "refused again after that download");
    }

    #[test]
    fn a_cleared_list_stays_undecided_and_fills_again_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let waiting = || {
            run(json!({ "command": "overview" }))["waiting"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| (w["version"].clone(), w["asked"].clone()))
                .collect::<Vec<_>>()
        };
        let failed = || run(json!({ "command": "overview" }))["not_set_up"].as_array().unwrap().len();
        store.record(event("a", "1.1.0", "too-new", Some(now() - DAY)));
        for tool in ["zsh > curl", "curl", "zsh > java"] {
            store.record(Event { result: "untrusted", detail: "registry.example".into(), tool: tool.into(), ..event("", "", "ok", None) });
        }
        assert_eq!((waiting().len(), failed()), (1, 3));

        run(json!({ "command": "clear-waiting" }));
        assert_eq!(waiting(), []);
        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["waiting"], json!([]));
        assert!(run(json!({ "command": "settings" }))["approvals"].as_array().unwrap().is_empty(), "nothing was allowed");
        // Only listed again, so nobody asked for it.
        store.record(Event { at: now() + 5, ..event("a", "1.1.0", HELD, Some(now() - DAY)) });
        assert_eq!(waiting(), [(json!("1.1.0"), json!(false))]);

        run(json!({ "command": "forget-failed", "program": "curl" }));
        assert_eq!(failed(), 1);
        run(json!({ "command": "forget-failed", "program": null }));
        assert_eq!(failed(), 0);
    }

    #[test]
    fn every_refusal_is_told_and_a_vulnerable_one_can_be_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let refused = |package: &str, result: &'static str, at: i64| Event { at, ..event(package, "1.0.0", result, None) };
        let told = |since: i64| {
            let n = run(json!({ "command": "notices", "since": since }));
            let mut all: Vec<_> = n["blocked"].as_array().unwrap().iter().map(|b| b["package"].as_str().unwrap().to_owned()).collect();
            all.sort();
            all
        };
        let start = now() - 2 * 3600;
        for (package, result) in [("bad", "malware"), ("old", "vulnerable"), ("plain", "insecure"), ("never", "denied")] {
            store.record(refused(package, result, start));
        }
        store.flush();
        assert_eq!(told(start - 1), ["bad", "never", "old", "plain"]);
        // A build that tries again does not ring again, malware does.
        store.record(refused("old", "vulnerable", start + 600));
        store.record(refused("bad", "malware", start + 600));
        store.flush();
        assert_eq!(told(start + 1), ["bad"]);

        let listed = || {
            let o = run(json!({ "command": "overview" }));
            let mut all: Vec<_> = o["blocked"].as_array().unwrap().iter().map(|b| b["package"].as_str().unwrap().to_owned()).collect();
            all.sort();
            all
        };
        assert_eq!(listed(), ["bad", "never", "old", "plain"]);
        for package in ["old", "bad"] {
            run(json!({ "command": "allow", "ecosystem": "npm", "package": package, "version": "1.0.0", "once": true }));
        }
        assert_eq!(listed(), ["bad", "never", "plain"], "no approval ever hides malware");
        let approvals = run(json!({ "command": "settings" }))["approvals"].clone();
        assert!(approvals.as_array().unwrap().iter().all(|a| a["once"] == true && a["expires"].is_i64()), "{approvals}");
        // Once it came through, the refusal from before is settled, also after the approval is gone.
        store.record(Event { at: now(), ..event("old", "1.0.0", "ok", None) });
        for a in approvals.as_array().unwrap() {
            run(json!({ "command": "revoke", "id": a["id"] }));
        }
        store.flush();
        assert_eq!(listed(), ["bad", "never", "plain"]);
    }

    #[test]
    fn what_a_person_types_to_allow_is_written_as_the_registry_does() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).map_err(|e| e.to_string());
        run(json!({ "command": "trust", "ecosystem": "pypi", "pattern": " Typing_Extensions " })).unwrap();
        run(json!({ "command": "allow", "ecosystem": "pypi", "package": "Some_Name", "version": " 1.0 " })).unwrap();
        for pattern in ["*", "a*", "two words"] {
            assert_eq!(
                run(json!({ "command": "trust", "ecosystem": "npm", "pattern": pattern })),
                Err("not-a-pattern".into()),
                "{pattern}"
            );
        }
        assert!(run(json!({ "command": "allow", "ecosystem": "npm", "package": "a", "version": " " })).is_err());
        let s = run(json!({ "command": "settings" })).unwrap();
        assert_eq!(s["trusted"][0]["pattern"], "typing-extensions");
        assert_eq!((&s["approvals"][0]["package"], &s["approvals"][0]["version"]), (&json!("some-name"), &json!("1.0")));
    }

    #[test]
    fn what_only_archived_projects_use_is_left_out_unless_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let used = |package: &str, project: &str| store.record(Event { project: project.into(), ..event(package, "1.0.0", "ok", None) });
        used("old-only", "/old");
        used("old-only", "");
        used("part-only", "/old/.worktrees/x");
        used("shared", "/old");
        used("shared", "/new");
        used("cached", "");
        store.flush();
        store.link_folder("/old/.worktrees/x", "/old", "worktree").unwrap();
        let listed = |more: Value| {
            let mut c = json!({ "command": "packages", "search": "", "ecosystem": null, "project": null, "state": "all" });
            c.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let answer = run(c);
            let mut all: Vec<_> =
                answer["packages"].as_array().unwrap().iter().map(|p| p["package"].as_str().unwrap().to_owned()).collect();
            all.sort();
            (all, answer)
        };
        assert_eq!(listed(json!({})).0.len(), 4);
        run(json!({ "command": "archive-project", "path": "/old", "on": true }));
        let (active, answer) = listed(json!({}));
        assert_eq!(active, ["cached", "shared"]);
        let shared = answer["packages"].as_array().unwrap().iter().find(|p| p["package"] == "shared").unwrap();
        assert_eq!(shared["projects"], json!(["/new"]), "the archived one is not named");
        assert_eq!((&answer["total"], &answer["ecosystems"][0]["n"]), (&json!(2), &json!(2)));
        assert_eq!(listed(json!({ "archived": true })).0.len(), 4);
        assert_eq!(listed(json!({ "project": "/old" })).0, ["old-only", "shared"], "a chosen one is shown");
        store.forget_folder("/old").unwrap();
        assert!(store.archived().unwrap().contains("/old"), "a person chose it");
        let projects = run(json!({ "command": "projects" }))["projects"].clone();
        let archived = |path: &str| projects.as_array().unwrap().iter().find(|p| p["path"] == path).unwrap()["archived"].clone();
        assert_eq!((archived("/old"), archived("/old/.worktrees/x"), archived("/new")), (json!(true), json!(true), json!(false)));
        run(json!({ "command": "archive-project", "path": "/old", "on": false }));
        assert_eq!(listed(json!({})).0.len(), 4);
    }

    #[test]
    fn a_person_can_follow_and_decide_everything_that_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        for e in [
            event("a", "1.0.0", "ok", None),
            event("a", "1.1.0", "too-new", Some(now() - DAY)),
            event("@s/b", "2.0.0", HELD, Some(now() - DAY)),
            event("c", "3.0.0", "malware", None),
        ] {
            store.record(e);
        }
        let o = run(json!({ "command": "overview" }));
        let waiting = o["waiting"].as_array().unwrap();
        assert_eq!(waiting.len(), 2);
        assert_eq!((&waiting[0]["package"], &waiting[0]["asked"], &waiting[0]["used"]), (&json!("a"), &json!(true), &json!("1.0.0")));
        assert_eq!((&waiting[1]["asked"], &waiting[1]["publisher"]), (&json!(false), &json!("@s/*")));
        let npm = o["lanes"].as_array().unwrap().iter().find(|l| l["id"] == "npm").unwrap();
        assert_eq!((&npm["bars"][23], npm["marks"].as_array().unwrap().len()), (&json!(1), 2));
        assert_eq!(o["blocked"][0]["package"], "c");

        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["waiting"].as_array().unwrap().len(), 1, "only what was asked for");
        run(json!({ "command": "keep-waiting", "ecosystem": "npm", "package": "a", "version": "1.1.0" }));
        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["waiting"], json!([]));

        run(json!({ "command": "allow", "ecosystem": "npm", "package": "a", "version": "1.1.0" }));
        run(json!({ "command": "trust", "ecosystem": "npm", "pattern": "@s/*" }));
        assert_eq!(run(json!({ "command": "overview" }))["waiting"], json!([]));
        let allowed = run(json!({ "command": "settings" }))["approvals"][0].clone();
        assert!((now() + 5 * DAY..=now() + 6 * DAY).contains(&allowed["old_enough_at"].as_i64().unwrap()));
        let id = allowed["id"].clone();
        run(json!({ "command": "revoke", "id": id }));
        assert_eq!(run(json!({ "command": "overview" }))["waiting"].as_array().unwrap().len(), 1);

        run(json!({ "command": "allow-all", "minutes": 15 }));
        let status = run(json!({ "command": "overview" }));
        assert!(status["status"]["paused_until"].as_i64().unwrap() > now() + 800 && status["waiting"] == json!([]));
        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["paused_until"], status["status"]["paused_until"]);
        run(json!({ "command": "resume" }));
        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["paused_until"], Value::Null);
        assert_eq!(run(json!({ "command": "overview" }))["status"]["paused_until"], Value::Null);

        assert_eq!(
            run(json!({ "command": "packages", "search": "SHOP", "ecosystem": null, "state": "all" }))["packages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(run(json!({ "command": "packages", "search": "", "ecosystem": "cargo", "state": "blocked" }))["packages"], json!([]));
        assert_eq!(run(json!({ "command": "projects" }))["projects"][0]["packages"], 1);
        run(json!({ "command": "name-project", "path": *SHOP, "name": " Web shop " }));
        store.link_folder(&SHOP, "/p/main", "worktree").unwrap();
        run(json!({ "command": "name-project", "path": *SHOP, "name": "Web shop", "part_of": "" }));
        store.link_folder(&SHOP, "/p/main", "worktree").unwrap();
        assert_eq!(
            run(json!({ "command": "overview" }))["folders"],
            json!([{ "path": *SHOP, "name": "Web shop", "part_of": "", "kind": "chosen", "archived": false }]),
            "a person has the last word"
        );
        let own = json!({ "command": "name-project", "path": *SHOP, "name": "", "part_of": *SHOP });
        assert!(answer(&store, serde_json::from_value(own).unwrap()).is_err());
        let s = run(json!({ "command": "statistics", "days": 7 }));
        assert_eq!(
            (&s["series"][0]["n"], s["ecosystems"].as_array().unwrap().iter().map(|e| e["held"].as_i64().unwrap()).sum::<i64>()),
            (&json!(1), 2)
        );
        assert!(explain(&store, "npm", "a", "1.1.0").unwrap()["explanation"].as_str().unwrap().contains("Approve it"));
        assert_eq!(explain(&store, "npm", "a", "1.1.0").unwrap()["used_before_and_fine"], "1.0.0");

        store.update_advisories(&["GHSA-1", "GHSA-2"].map(|id| guardian_core::advisory::parse(json!({ "id": id, "summary": "Reads too much", "affected": [{ "package": { "ecosystem": "npm", "name": "a" },
            "ranges": [{ "type": "SEMVER", "events": [{ "introduced": "0" }, { "fixed": if id == "GHSA-1" { "1.0.5" } else { "1.2.0" } }] }] }] }).to_string().as_bytes()).unwrap())).unwrap();
        let p = run(json!({ "command": "packages", "search": "", "project": *SHOP, "state": "problem" }));
        assert_eq!(
            (p["packages"].as_array().unwrap().len(), &p["packages"][0]["problems"], &p["packages"][0]["fixed_in"]),
            (1, &json!(2), &json!("1.2.0")),
            "one row per version"
        );
        assert_eq!(p["projects"], json!([{ "path": *SHOP, "n": 1, "archived": false }]));
        assert_eq!(run(json!({ "command": "packages", "search": "", "project": "/p", "state": "all" }))["packages"], json!([]));
        let d = run(json!({ "command": "details", "ecosystem": "npm", "package": "a", "version": "1.0.0" }));
        assert_eq!(
            (&d["update_to"], &d["reports"][0]["summary"], &d["uses"][0]["project"]),
            (&json!("1.2.0"), &json!("Reads too much"), &json!(*SHOP))
        );
        let found = run(json!({ "command": "advisories", "search": "reads" }));
        assert_eq!((&found["found"][0]["affected"], &found["more"]), (&json!(["1.0.0"]), &json!(false)));
    }

    #[test]
    fn records_of_one_problem_are_shown_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        store.record(event("a", "1.0.0", "ok", None));
        store.flush();
        store.update_advisories(&[("GHSA-1", "1.2.0"), ("PYSEC-1", "1.3.0")].map(|(id, fixed)| guardian_core::advisory::parse(json!({ "id": id, "aliases": ["CVE-2026-1"], "summary": "Reads too much", "affected": [{ "package": { "ecosystem": "npm", "name": "a" },
            "ranges": [{ "type": "SEMVER", "events": [{ "introduced": "0" }, { "fixed": fixed }] }] }] }).to_string().as_bytes()).unwrap())).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let mark = |advisory: &str, reason: Option<&str>| {
            run(
                json!({ "command": "not-relevant", "project": *SHOP, "ecosystem": "npm", "package": "a", "advisory": advisory, "reason": reason }),
            )
        };
        let details = || run(json!({ "command": "details", "ecosystem": "npm", "package": "a", "version": "1.0.0" }));
        let d = details();
        let one = &d["reports"][0];
        assert_eq!(d["reports"].as_array().unwrap().len(), 1);
        assert_eq!(
            (&one["id"], &one["also"], &one["cves"], &one["fixed_in"]),
            (&json!("GHSA-1"), &json!(["PYSEC-1"]), &json!(["CVE-2026-1"]), &json!("1.3.0"))
        );
        for search in ["PYSEC-1", "reads", "CVE-2026-1"] {
            let found = run(json!({ "command": "advisories", "search": search }));
            assert_eq!(found["found"].as_array().unwrap().len(), 1, "{search}");
            assert_eq!((&found["found"][0]["id"], &found["found"][0]["affected"]), (&json!("GHSA-1"), &json!(["1.0.0"])), "{search}");
        }
        // A mark that holds the other name shows under the report, once for each project.
        mark("PYSEC-1", Some("Only used while building"));
        store.query("SELECT 1", [], |_| Ok(())).unwrap();
        assert!(findings(&store, None).unwrap().is_empty());
        assert_eq!(details()["not_relevant"], json!([{ "project": *SHOP, "advisory": "GHSA-1", "reason": "Only used while building" }]));
        mark("GHSA-1", None);
        assert_eq!((findings(&store, None).unwrap().len(), details()["not_relevant"].as_array().unwrap().len()), (1, 0));
    }

    #[test]
    fn the_last_days_are_told_by_day() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        store.record(event("a", "1.0.0", "ok", None));
        store.flush();
        let now = now();
        let (today, before) = (store.day(now, 0).unwrap(), store.day(now, 2).unwrap());
        let record = |id: &str, ecosystem: &str, package: &str, severity: &str, published: &str| {
            guardian_core::advisory::parse_since(json!({ "id": id, "summary": "Reads too much", "details": "All of it", "published": format!("{published}T00:00:00Z"), "database_specific": { "severity": severity },
                "affected": [{ "package": { "ecosystem": ecosystem, "name": package }, "ranges": [{ "type": "SEMVER", "events": [{ "introduced": "0" }, { "fixed": "2.0.0" }] }] }] }).to_string().as_bytes(), "2000-01-01").unwrap()
        };
        store
            .update_advisories(&[
                record("GHSA-mine", "npm", "a", "LOW", &today),
                record("GHSA-1", "npm", "b", "HIGH", &today),
                record("GHSA-2", "npm", "b", "CRITICAL", &today),
                record("GHSA-3", "npm", "c", "LOW", &today),
                record("MAL-1", "npm", "d", "", &before),
                record("GHSA-4", "PyPI", "e", "CRITICAL", &before),
                record("GHSA-old", "npm", "f", "CRITICAL", "2020-01-01"),
            ])
            .unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();

        let feed = run(json!({ "command": "feed" }));
        assert_eq!(feed["today"], today.as_str());
        // Only what is used here, and only high and critical. The two of one package are one row.
        assert_eq!(feed["days"].as_array().unwrap().len(), 2);
        let first = &feed["days"][0];
        assert_eq!((&first["day"], &first["hidden"], first["rows"].as_array().unwrap().len()), (&json!(today), &json!(2), 1));
        assert_eq!(
            (&first["rows"][0]["advisory"], &first["rows"][0]["severity"], &first["rows"][0]["more"]),
            (&json!("GHSA-2"), &json!("Critical"), &json!(1))
        );
        assert_eq!((&feed["days"][1]["malware"][0]["n"], &feed["days"][1]["rows"]), (&json!(1), &json!([])));
        // What concerns this Mac is there whatever its rating.
        assert_eq!((&feed["you"][0]["advisory"], &feed["older"]), (&json!("GHSA-mine"), &json!(0)));

        let feed = run(json!({ "command": "feed", "all": true, "every": true }));
        assert_eq!(feed["days"][0]["rows"].as_array().unwrap().len(), 3);
        assert_eq!(feed["days"][1]["rows"][0]["advisory"], "GHSA-4");

        let details = run(json!({ "command": "details", "ecosystem": "npm", "package": "a", "version": "" }));
        assert_eq!(details["reports"][0]["text"], "All of it");

        // What was worked out from the reports is kept, but not past a change of them or of what is exploited.
        let rows = || run(json!({ "command": "feed" }))["days"][0]["rows"].clone();
        assert_eq!(rows(), rows());
        store.update_advisories(&[record("GHSA-5", "npm", "a", "CRITICAL", &today)]).unwrap();
        assert_eq!(rows().as_array().unwrap().len(), 2, "a report that just came");
        let listed = guardian_registry::exploited::Exploited {
            cve: "GHSA-3".into(),
            added: today.clone(),
            vendor: String::new(),
            product: String::new(),
            name: String::new(),
        };
        store.set_exploited(&[listed]).unwrap();
        assert!(
            rows().as_array().unwrap().iter().any(|r| r["package"] == "c" && r["exploited"] == true),
            "a low one that is exploited now"
        );
    }

    #[test]
    fn feeds_bring_news_that_is_told_by_the_rules() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let now = now();
        let today = store.day(now, 0).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let item = |key: &str, subject: &str, severity| news::Item {
            key: key.into(),
            kind: news::Kind::Breach,
            day: today.clone(),
            severity,
            subject: subject.into(),
            title: "Taken".into(),
            summary: String::new(),
            cves: vec![],
        };
        let feed = news::by_id("pwnwatch").unwrap();

        run(json!({ "command": "set", "key": "feed:pwnwatch", "value": 1 }));
        store.set_news(feed, &[item("old", "Apache", 4)], "v", now).unwrap();
        run(json!({ "command": "alert-words", "words": ["apache"] }));
        store
            .set_news(feed, &[item("old", "Apache", 4), item("new", "Apache Foundation", 3), item("quiet", "Relay", 2)], "v", now)
            .unwrap();

        // Only what came after the feed was turned on is news, and only by the rules.
        let told = run(json!({ "command": "notices", "since": now - 10 }));
        assert_eq!(told["news"].as_array().unwrap().len(), 1);
        assert_eq!(
            (&told["news"][0]["subject"], &told["news"][0]["severity"], &told["news"][0]["url"]),
            (&json!("Apache Foundation"), &json!("High"), &json!("https://pwn.watch/i/new"))
        );
        let alerts = run(json!({ "command": "alerts" }));
        assert_eq!((&alerts["total"], &alerts["list_min"], &alerts["rest_min"]), (&json!(2), &json!(3), &json!(0)));

        // What a feed says about an exploited problem does not take CISA's word for it away, shown or not.
        store
            .set_exploited(&[guardian_registry::exploited::Exploited {
                cve: "CVE-2026-1".into(),
                added: today.clone(),
                vendor: "V".into(),
                product: "Relay".into(),
                name: "N".into(),
            }])
            .unwrap();
        store
            .set_news(
                feed,
                &[
                    item("old", "Apache", 4),
                    item("new", "Apache Foundation", 3),
                    news::Item { cves: vec!["CVE-2026-1".into()], ..item("quiet", "Relay", 2) },
                ],
                "v",
                now,
            )
            .unwrap();

        let shown = run(json!({ "command": "feed" }));
        assert_eq!(shown["days"][0]["exploited"].as_array().unwrap().len(), 1);
        assert_eq!(shown["listed"].as_array().unwrap().len(), 2);
        assert_eq!((shown["days"][0]["news"].as_array().unwrap().len(), &shown["days"][0]["hidden"]), (2, &json!(1)));

        // Turned off, what it brought is gone.
        run(json!({ "command": "set", "key": "feed:pwnwatch", "value": 0 }));
        assert_eq!(run(json!({ "command": "alerts" }))["total"], 0);
    }

    #[test]
    fn what_attackers_use_comes_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        store.record(event("a", "1.0.0", "ok", None));
        store.flush();
        store.update_advisories(&[("GHSA-bad", "CVE-2026-1001", "CRITICAL"), ("GHSA-used", "CVE-2026-1002", "LOW")].map(|(id, cve, severity)| guardian_core::advisory::parse(json!({ "id": id, "aliases": [cve], "summary": "Reads too much", "database_specific": { "severity": severity },
            "affected": [{ "package": { "ecosystem": "npm", "name": "a" }, "ranges": [{ "type": "SEMVER", "events": [{ "introduced": "0" }, { "fixed": "1.2.0" }] }] }] }).to_string().as_bytes()).unwrap())).unwrap();
        let listed = |cve: &str| guardian_registry::exploited::Exploited {
            cve: cve.into(),
            added: "2026-12-30".into(),
            vendor: "Acme".into(),
            product: "Server".into(),
            name: "Reads files".into(),
        };
        store.set_exploited(&[listed("CVE-2026-1002"), listed("CVE-2026-2000")]).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();

        assert_eq!(
            findings(&store, None).unwrap().iter().map(|f| (f.advisory.as_str(), f.exploited)).collect::<Vec<_>>(),
            [("GHSA-used", true), ("GHSA-bad", false)]
        );
        let d = run(json!({ "command": "details", "ecosystem": "npm", "package": "a", "version": "1.0.0" }));
        assert_eq!((&d["reports"][0]["id"], &d["reports"][0]["exploited"]), (&json!("GHSA-used"), &json!(true)));
        // The row keeps the higher rating of the other problem.
        let row =
            &run(json!({ "command": "packages", "search": "", "ecosystem": null, "project": null, "state": "problem" }))["packages"][0];
        assert_eq!((&row["exploited"], &row["severity"]), (&json!(true), &json!("Critical")));
        // What has a row for a package is not listed once more.
        let found = run(json!({ "command": "advisories", "search": "CVE-2026" }));
        assert_eq!(found["exploited"].as_array().unwrap().len(), 1);
        assert_eq!(found["exploited"][0]["url"], "https://nvd.nist.gov/vuln/detail/CVE-2026-2000");
        assert_eq!(run(json!({ "command": "advisories", "search": "acme", "ecosystem": "npm" }))["exploited"], json!([]));
    }

    #[test]
    fn the_revoke_warning_outlives_the_package_for_a_while() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let warned = |present, now| revoke::warning(&store, present, now).unwrap().is_some();
        assert!(!warned(false, 10) && warned(true, 10), "a project still has it");
        store.record(event("a", "1.0.0", "ok", None));
        store.flush();
        let report = |id: &str, at| {
            let body = format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"npm","name":"a"}},"versions":["1.0.0"]}}]}}"#);
            store.update_advisories(&[guardian_core::advisory::parse(body.as_bytes()).unwrap()]).unwrap();
            store.find_alerts(at).unwrap();
        };
        report("GHSA-1", 10);
        assert!(!warned(false, 10), "a vulnerability is no reason to wait");
        report("MAL-1", 20);
        assert!(warned(false, 20 + 30 * DAY - 1), "also once the package was removed");
        assert!(!warned(false, 20 + 30 * DAY));
    }

    #[test]
    fn an_extension_listed_for_two_galleries_is_one_thing_on_the_overview() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        for (id, gallery) in [("MAL-1", "VSCode"), ("MAL-2", "VSCode:https://open-vsx.org")] {
            let body =
                format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"{gallery}","name":"a.b"}},"versions":["1.0.0"]}}]}}"#);
            store.update_advisories(&[guardian_core::advisory::parse(body.as_bytes()).unwrap()]).unwrap();
        }
        for gallery in ["vscode", "openvsx"] {
            store.import(gallery, "Visual Studio Code", 10, &[("a.b".to_owned(), "1.0.0".to_owned())]).unwrap();
        }
        let seen = overview(&store, now()).unwrap();
        assert_eq!((seen["malware"].as_array().unwrap().len(), seen["problems"].as_u64()), (1, Some(1)));
        assert_eq!(findings(&store, None).unwrap().len(), 2, "each gallery is still named where packages are listed");
    }

    #[test]
    fn what_is_not_relevant_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let place = |n: &str| {
            let p = dir.path().join(n);
            std::fs::create_dir(&p).unwrap();
            p.to_str().unwrap().to_owned()
        };
        let (main, tree, other) = (place("main"), place("tree"), place("other"));
        for p in [&main, &tree] {
            store.record(Event { project: p.clone(), ..event("a", "1.0.0", "ok", None) });
        }
        store.flush();
        store.link_folder(&tree, &main, "worktree").unwrap();
        for id in ["GHSA-1", "MAL-1"] {
            let body =
                format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"npm","name":"a"}},"versions":["1.0.0","1.1.0"]}}]}}"#);
            store.update_advisories(&[guardian_core::advisory::parse(body.as_bytes()).unwrap()]).unwrap();
        }
        assert_eq!(store.find_alerts(10).unwrap().len(), 2);
        let mark = |advisory: &str, reason: Option<&str>| {
            answer(&store, serde_json::from_value(json!({ "command": "not-relevant", "project": main, "ecosystem": "npm", "package": "a", "advisory": advisory, "reason": reason })).unwrap())
        };
        assert!(mark("MAL-1", Some("no")).is_err(), "malware is always relevant");
        assert!(mark("GHSA-1", Some(" ")).is_err() && mark("GHSA-2", Some("x")).is_err());
        mark("GHSA-1", Some("Only used while building")).unwrap();
        let ids = |store: &Store| findings(store, None).unwrap().into_iter().map(|f| f.advisory).collect::<Vec<_>>();
        assert_eq!(ids(&store), ["MAL-1"], "for its worktree as well");
        let shown = projects(&store).unwrap();
        for p in shown["projects"].as_array().unwrap() {
            assert_eq!((p["problems"].as_array().unwrap().len(), &p["not_relevant"][0]["from"]), (1, &json!(main)));
        }
        assert_eq!(store.query("SELECT advisory FROM alert WHERE done=0", [], |r| r.get::<_, String>(0)).unwrap(), ["MAL-1"]);
        store.import("npm", &main, 30, &[("a".to_owned(), "1.1.0".to_owned())]).unwrap();
        assert_eq!(store.find_alerts(30).unwrap().len(), 1, "another version there: only the malware");
        store.import("npm", &other, 40, &[("a".to_owned(), "1.1.0".to_owned())]).unwrap();
        assert_eq!(store.find_alerts(40).unwrap().len(), 1, "another project was not marked");
        mark("GHSA-1", None).unwrap();
        assert!(ids(&store).iter().any(|i| i == "GHSA-1") && store.irrelevant().unwrap().is_empty());
    }

    #[test]
    fn deleted_folders_are_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let (kept, lost) = (dir.path().join("kept"), dir.path().join("lost"));
        std::fs::create_dir(&kept).unwrap();
        let (kept, lost, away) = (kept.to_str().unwrap(), lost.to_str().unwrap(), "/Volumes/a drive that is not here/p");
        for p in [kept, lost, away] {
            store.record(Event { project: p.into(), ..event("a", "1.0.0", "ok", None) });
        }
        store.flush();
        store.name_folder(lost, "Mine", None).unwrap();
        store.link_folder("/nowhere/tree", kept, "worktree").unwrap();
        store.link_folder("/private/tmp/agent-none/s/42/x", kept, "scratch").unwrap();
        let report = |id: &str| {
            let body = format!(r#"{{"id":"{id}","affected":[{{"package":{{"ecosystem":"npm","name":"a"}},"versions":["1.0.0"]}}]}}"#);
            store.update_advisories(&[guardian_core::advisory::parse(body.as_bytes()).unwrap()]).unwrap();
        };
        let concerns = |p: &str| {
            findings(&store, None)
                .unwrap()
                .into_iter()
                .filter(|f| f.projects.iter().any(|q| q == p))
                .map(|f| f.advisory)
                .collect::<Vec<_>>()
        };
        report("GHSA-before");
        store.find_alerts(90).unwrap();
        tidy(&store, 100).unwrap();
        assert!(concerns(lost).is_empty(), "nothing left to fix there");
        report("GHSA-after");
        assert_eq!(store.find_alerts(200).unwrap().len(), 1);
        assert_eq!(concerns(lost), ["GHSA-after"], "news about what it used");
        assert_eq!(concerns(kept).len(), 2);
        tidy(&store, 99 + 14 * DAY).unwrap();
        assert_eq!(concerns(lost), ["GHSA-after"], "still kept");
        store.set(KEEP_DELETED, 20).unwrap();
        tidy(&store, 100 + 14 * DAY).unwrap();
        assert_eq!(concerns(lost), ["GHSA-after"], "a longer time was chosen");
        tidy(&store, 100 + 20 * DAY).unwrap();
        let mut left = store.query("SELECT project FROM used WHERE project != ''", [], |r| r.get::<_, String>(0)).unwrap();
        left.sort();
        assert_eq!(left, [away, kept], "a drive that is not connected may come back");
        assert_eq!(store.folders().unwrap().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), [lost], "a chosen name stays");
    }

    #[test]
    fn scratch_folders_find_their_project() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let session = "/private/tmp/agent-1/s/42/scratchpad";
        for p in [
            "/Users/me/web.shop".to_owned(),
            format!("{session}/a"),
            format!("{session}/b/c"),
            "/private/tmp/agent-1/s/43/x".into(),
            "/private/tmp/agent-1/-Users-me-web-shop/7/y".into(),
        ] {
            store.record(Event { project: p, ..event("a", "1.0.0", "ok", None) });
        }
        store.flush();
        store.name_folder(&format!("{session}/a"), "", Some("/Users/me/web.shop")).unwrap();
        find_owners(&store).unwrap();
        let folders = store.folders().unwrap();
        let of = |p: &str| folders.iter().find(|f| f.path == p).map(|f| f.part_of.as_str());
        assert_eq!(of(&format!("{session}/b/c")), Some("/Users/me/web.shop"), "next to one that a person assigned");
        assert_eq!(of("/private/tmp/agent-1/-Users-me-web-shop/7/y"), Some("/Users/me/web.shop"), "has the project in its name");
        assert_eq!(of("/private/tmp/agent-1/s/43/x"), None, "another session");
    }

    #[test]
    fn only_a_version_that_a_person_allowed_counts_as_allowed_early() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let early = |package: &str| explain(&store, "npm", package, "1.0.0").unwrap()["allowed_early"].clone();
        store.record(event("fresh", "1.0.0", "too-new", Some(now() - 3600)));
        assert_eq!((early("fresh"), early("never-seen")), (json!(false), json!(false)));
        answer(
            &store,
            serde_json::from_value(json!({ "command": "allow", "ecosystem": "npm", "package": "fresh", "version": "1.0.0" })).unwrap(),
        )
        .unwrap();
        assert_eq!((early("fresh"), early("never-seen")), (json!(true), json!(false)));
        answer(
            &store,
            serde_json::from_value(json!({ "command": "rule", "kind": "deny", "ecosystem": "npm", "pattern": "fresh", "on": true }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(early("fresh"), false, "never allowed wins");
    }

    #[test]
    fn swift_packages_are_shown_without_a_lane_and_moved_versions_are_told() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let project = SHOP.as_str();
        let pins = [["github.com/x/a", "1.0.0"], ["github.com/x/b", "branch main @ f455c29"]];
        run(json!({ "command": "import", "ecosystem": "swift", "project": project, "at": 5, "pins": pins }));
        let found = |commit: &str, at: i64| json!({ "project": project, "package": "https://github.com/X/a.git", "version": "1.0.0", "stands_for": commit, "at": at });
        run(json!({ "command": "stamps", "ecosystem": "swift", "found": [found(&a, 1), found(&b, 2)] }));

        let overview = run(json!({ "command": "overview" }));
        let moved = json!([{ "ecosystem": "swift", "name": "Swift", "package": "github.com/x/a", "version": "1.0.0" }]);
        assert_eq!(overview["moved"], moved);
        let lanes: Vec<_> = overview["lanes"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap()).collect();
        assert_eq!(lanes, ["maven", "npm"], "only Swift was seen, so the usual ones are shown");
        assert_eq!(run(json!({ "command": "notices", "since": 0 }))["moved"], moved);
        assert!(run(json!({ "command": "notices", "since": now() }))["moved"].as_array().unwrap().is_empty());
        assert_eq!(run(json!({ "command": "projects" }))["projects"][0]["moved"], moved);
        assert!(run(json!({ "command": "statistics", "days": 7 }))["ecosystems"].as_array().unwrap().iter().all(|e| e["id"] != "swift"));
        assert!(
            run(json!({ "command": "settings" }))["waits"]
                .as_array()
                .unwrap()
                .iter()
                .all(|e| e["id"] != "swift" && e["ecosystem"] != "swift")
        );

        let rows = run(json!({ "command": "packages", "search": "", "state": "all" }));
        let row = |name: &str| rows["packages"].as_array().unwrap().iter().find(|r| r["package"] == name).unwrap().clone();
        assert_eq!((&row("github.com/x/a")["moved"], &row("github.com/x/a")["check"]), (&json!(true), &Value::Null));
        assert_eq!(row("github.com/x/b")["unversioned"], true);
        assert!(rows["ecosystems"].as_array().unwrap().iter().any(|e| e["id"] == "swift"));

        let details = run(json!({ "command": "details", "ecosystem": "swift", "package": "github.com/x/a", "version": "1.0.0" }));
        assert_eq!((&details["outside"], &details["check"], &details["moved"]["open"]), (&json!(true), &Value::Null, &json!(true)));
        assert_eq!(details["moved"]["sights"][1]["compare"], format!("https://github.com/x/a/compare/{a}...{b}"));
        let explained = explain(&store, "swift", "github.com/x/a", "1.0.0").unwrap();
        assert!(explained["explanation"].as_str().unwrap().contains("Do not update"), "{explained}");

        let fine = json!({ "command": "moved-fine", "ecosystem": "swift", "package": "github.com/x/a", "version": "1.0.0", "stands_for": [b], "reason": " " });
        assert!(answer(&store, serde_json::from_value(fine.clone()).unwrap()).is_err(), "a reason is needed");
        let mut fine = fine;
        fine["reason"] = "The authors wrote why".into();
        run(fine);
        assert!(run(json!({ "command": "overview" }))["moved"].as_array().unwrap().is_empty());
        assert_eq!(
            run(json!({ "command": "details", "ecosystem": "swift", "package": "github.com/x/a", "version": "1.0.0" }))["moved"]["sights"]
                [1]["fine"],
            "The authors wrote why"
        );
    }

    #[test]
    fn downloads_that_went_past_us_are_listed_and_compared() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap());
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let file = |package: &str, sha256: &str| json!({ "package": package, "version": "1", "sha256": sha256, "at": 5 });
        let files = [file("cask/free", &a), file("cask/bad", &b), file("jq", &a), file("cask/short", "abc")];
        run(json!({ "command": "downloads", "ecosystem": "homebrew", "files": files })).unwrap();
        assert!(run(json!({ "command": "downloads", "ecosystem": "npm", "files": [] })).is_err(), "everything of npm passes through us");

        let list = dir.path().join("list");
        std::fs::write(
            &list,
            format!(r#"[{{"token":"free","version":"1","sha256":"no_check"}},{{"token":"bad","version":"1","sha256":"{a}"}}]"#),
        )
        .unwrap();
        store.import_listed(by_id("homebrew").unwrap(), &list, now()).unwrap();
        let rows = run(json!({ "command": "packages", "search": "", "state": "all" })).unwrap();
        let mut seen: Vec<_> = rows["packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["package"].as_str().unwrap().to_owned(), r["check"].as_str().unwrap().to_owned()))
            .collect();
        seen.sort();
        assert_eq!(seen, [("cask/bad".into(), "differs".into()), ("cask/free".into(), "no-checksum".into())]);
        let differing = json!([{ "ecosystem": "homebrew", "name": "Homebrew", "package": "cask/bad", "version": "1" }]);
        assert_eq!(run(json!({ "command": "overview" })).unwrap()["differing"], differing);
        assert_eq!(run(json!({ "command": "notices", "since": 0 })).unwrap()["differing"], differing);
        let details = run(json!({ "command": "details", "ecosystem": "homebrew", "package": "cask/bad", "version": "1" })).unwrap();
        assert_eq!(
            (&details["check"], &details["outside"], &details["page"]),
            (&json!("differs"), &json!(true), &json!("https://formulae.brew.sh/cask/bad"))
        );
    }

    #[test]
    fn only_names_that_cover_something_are_denied() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap());
        for pattern in ["*", "@/*", "acme*", "a b", "", "a*b"] {
            assert!(
                run(json!({ "command": "rule", "kind": "deny", "ecosystem": "npm", "pattern": pattern, "on": true })).is_err(),
                "{pattern}"
            );
        }
        run(json!({ "command": "rule", "kind": "deny", "ecosystem": "npm", "pattern": " @acme/* ", "on": true })).unwrap();
        run(json!({ "command": "rule", "kind": "unsigned", "ecosystem": "npm", "pattern": "left-pad", "on": true })).unwrap();
        let s = run(json!({ "command": "settings" })).unwrap();
        assert_eq!((&s["denied"][0]["pattern"], &s["unsigned"][0]["pattern"]), (&json!("@acme/*"), &json!("left-pad")));
        run(json!({ "command": "rule", "kind": "deny", "ecosystem": "npm", "pattern": "@acme/*", "on": false })).unwrap();
        assert_eq!(run(json!({ "command": "settings" })).unwrap()["denied"], json!([]));
    }

    #[test]
    fn nobody_can_be_trusted_by_a_pattern_for_everyone_and_settings_stay_in_range() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap());
        for pattern in ["*", "@/*", ".*", ""] {
            assert!(run(json!({ "command": "trust", "ecosystem": "npm", "pattern": pattern })).is_err());
        }
        run(json!({ "command": "set", "key": "min_age", "value": 60 })).unwrap();
        assert_eq!(store.policy().min_age, DAY);
        run(json!({ "command": "set", "key": "min_age", "value": 0 })).unwrap();
        assert_eq!(store.policy().min_age, 0);
        assert!(run(json!({ "command": "set", "key": "off", "value": 1 })).is_err());
        run(json!({ "command": "protection", "on": false })).unwrap();
        assert!(store.policy().off);

        let fingerprints = || run(json!({ "command": "settings" })).unwrap()["fingerprints"].clone();
        assert_eq!(fingerprints(), Value::Null);
        run(json!({ "command": "confirm-with", "fingerprints": "abc" })).unwrap();
        assert_eq!(fingerprints(), "abc");
        reset_confirmation(&store).unwrap();
        assert_eq!(fingerprints(), Value::Null);
        assert_eq!(run(json!({ "command": "notices", "since": 1 })).unwrap()["confirmation_reset"], true, "the person hears about it");
    }

    #[test]
    fn the_check_before_commits_reads_whether_versions_have_to_be_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        let published = || {
            let text = std::fs::read(dir.path().join(guardian_setup::COMMITS)).unwrap();
            serde_json::from_slice::<Value>(&text).unwrap()["pinned"].clone()
        };
        commits::publish(&store).unwrap();
        assert_eq!((published(), run(json!({ "command": "settings" }))["require_pinned"].clone()), (json!(true), json!(true)));
        run(json!({ "command": "set", "key": "require_pinned", "value": 0 }));
        assert_eq!((published(), run(json!({ "command": "settings" }))["require_pinned"].clone()), (json!(false), json!(false)));
    }

    #[test]
    fn what_comes_through_is_told_at_once_without_waiting_for_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let run = |c: Value| answer(&store, serde_json::from_value(c).unwrap()).unwrap();
        assert!(run(json!({ "command": "live" }))["recent"].as_array().unwrap().is_empty(), "a new Mac");
        store.record(event("left-pad", "1.3.0", "ok", None));
        store.record(event("evil", "1.0.0", "malware", None));
        // Not flushed: the window sees it before it is stored.
        let live = run(json!({ "command": "live" }));
        assert_eq!(live["seconds"].as_array().unwrap().len(), 120);
        assert_eq!(live["recent"][0]["package"], "evil");
        assert_eq!(live["recent"][1]["package"], "left-pad");
        let counted = |k: &str| live["seconds"].as_array().unwrap().iter().map(|s| s[k].as_i64().unwrap()).sum::<i64>();
        assert_eq!((counted("checked"), counted("blocked"), counted("waited")), (1, 1, 0));
    }
}

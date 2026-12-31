//! Watches which programs open files with secrets, if a person turned that on. It runs the helper (`macos/Watch`), sorts
//! what it reports (`guardian-watch`) and, if a person also gave a key, asks a model about what is not usual. Nothing is
//! ever refused or changed here.

use crate::mirrors::{Hidden, Secrets};
use guardian_core::{
    Store,
    store::{ALERT, Access},
};
use guardian_proxy::{Error, Upstream, body::Body, now};
use guardian_watch::{Level, Opening, accept, decider, judge};
use http::{Request, header};
use http_body_util::{BodyExt as _, Limited};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _},
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader},
    process::{Child, Command},
    sync::mpsc,
};

/// Settings: whether to watch, and whether to ask the model.
pub const ON: &str = "watch";
pub const MODEL: &str = "watch_model";
/// The account of the key in the keychain.
const ACCOUNT: &str = "openrouter";
/// The helper ends with these when macOS refuses it. The same numbers are in `macos/Watch/main.swift`.
const NOT_PERMITTED: i32 = 3;
/// How long after a helper ended on its own the next one is tried. A permission can be given at any time.
const AGAIN: Duration = Duration::from_secs(15);
/// Openings that are collected before they are written, so that an install does not write for each one.
const BATCH: Duration = Duration::from_secs(1);
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Status {
    /// `off`, `missing`, `running`, `no-access` or `failed`.
    state: &'static str,
    detail: String,
    model_problem: Option<String>,
    /// The day, as days since 1970, and how often the model was asked on it.
    asked: (i64, u32),
}

pub struct Watch {
    store: Arc<Store>,
    keys: Box<dyn Secrets>,
    helper: PathBuf,
    status: Mutex<Status>,
}

impl Watch {
    pub fn new(store: Arc<Store>, keys: Box<dyn Secrets>) -> Self {
        let helper = std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.parent()?.join(guardian_setup::service::WATCHER).join("Contents/MacOS/Guardian Watch")))
            .unwrap_or_default();
        Self { store, keys, helper, status: Mutex::new(Status { state: "off", ..Default::default() }) }
    }

    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_state(&self, state: &'static str, detail: String) {
        let mut status = self.status();
        if status.state != state || status.detail != detail {
            if state != "off" {
                guardian_log::info!(state, detail, "watching reads of secret files");
            }
            (status.state, status.detail) = (state, detail);
        }
    }

    fn is_on(&self, key: &str) -> bool {
        self.store.setting(key).ok().flatten().is_some_and(|v| v != 0)
    }

    fn has_key(&self) -> bool {
        matches!(self.keys.get(ACCOUNT), Ok(Some(_)))
    }

    /// For the app.
    pub fn list(&self) -> Result<Value, Error> {
        let has_key = self.has_key();
        let status = self.status();
        Ok(json!({
            "now": now(),
            "on": self.is_on(ON),
            "available": self.helper.is_file(),
            "state": status.state,
            "detail": status.detail,
            "model": { "on": self.is_on(MODEL), "has_key": has_key, "name": decider::MODEL, "problem": status.model_problem, "threshold": decider::THRESHOLD },
            "accesses": self.store.accesses()?,
            "accepted": self.store.accepted()?,
        }))
    }

    /// Keeps the person's key in the keychain, or forgets it.
    pub fn set_key(&self, key: Option<Hidden>) -> Result<(), Error> {
        match key.as_ref().map(|k| k.text().trim()).filter(|k| !k.is_empty()) {
            Some(key) => {
                // It goes into a header, so it has to be one word of plain letters.
                if key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
                    return Err("That does not look like a key.".into());
                }
                self.keys.set(ACCOUNT, key.as_bytes())?;
                self.store.audit("watch-key", "a key for the model was saved")?;
            }
            None => {
                self.keys.delete(ACCOUNT)?;
                self.store.audit("watch-key", "the key for the model was removed")?;
            }
        }
        self.status().model_problem = None;
        Ok(())
    }

    /// Starts and stops the helper as the setting says. Never returns.
    pub async fn run(self: Arc<Self>, upstream: Upstream) {
        let (ask, asked) = mpsc::channel(100);
        tokio::spawn(self.clone().ask_model(asked, upstream));
        let mut running: Option<Child> = None;
        let mut ended: Option<Instant> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tick.tick().await;
            // With all protection off, nothing is looked at.
            let wanted = self.is_on(ON) && !self.store.policy().off;
            if let Some(child) = &mut running {
                if !wanted {
                    let _ = child.kill().await;
                    running = None;
                    self.set_state("off", String::new());
                } else if let Ok(Some(end)) = child.try_wait() {
                    let mut why = String::new();
                    if let Some(errors) = child.stderr.take() {
                        let _ = errors.take(2000).read_to_string(&mut why).await;
                    }
                    let state = if end.code() == Some(NOT_PERMITTED) { "no-access" } else { "failed" };
                    self.set_state(state, why.lines().last().unwrap_or_default().to_owned());
                    running = None;
                    ended = Some(Instant::now());
                } else {
                    self.set_state("running", String::new());
                }
                continue;
            }
            if !wanted {
                ended = None;
                self.set_state("off", String::new());
            } else if !self.helper.is_file() {
                self.set_state("missing", String::new());
            } else if ended.is_none_or(|at| at.elapsed() >= AGAIN) {
                match self.start() {
                    Ok(mut child) => {
                        if let Some(out) = child.stdout.take() {
                            tokio::spawn(self.clone().follow(BufReader::new(out), ask.clone()));
                        }
                        running = Some(child);
                    }
                    Err(e) => {
                        self.set_state("failed", e.to_string());
                        ended = Some(Instant::now());
                    }
                }
            }
        }
    }

    fn start(&self) -> Result<Child, Error> {
        let places: String = guardian_secrets::places().iter().map(|w| format!("{}\n", w.path)).collect();
        let list = self.store.path().with_file_name("watch-places");
        let _ = fs::remove_file(&list);
        std::io::Write::write_all(&mut fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&list)?, places.as_bytes())?;
        let mut command = Command::new(&self.helper);
        command.arg(&list).args(homes()).env_clear().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        Ok(command.spawn()?)
    }

    /// Reads what the helper says until it ends.
    async fn follow(self: Arc<Self>, out: impl tokio::io::AsyncBufRead + Unpin, ask: mpsc::Sender<(Access, Value)>) {
        let sources: HashMap<String, (&str, &str)> =
            guardian_secrets::places().into_iter().map(|w| (w.path, (w.source, w.title))).collect();
        let mut lines = out.lines();
        let mut waiting: HashMap<String, (Access, Value)> = HashMap::new();
        let mut write = tokio::time::interval(BATCH);
        loop {
            tokio::select! {
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else { break };
                    let Ok(opening) = serde_json::from_str::<Opening>(&line) else { continue };
                    let (source, title) = sources.get(&opening.place).copied().unwrap_or(("", "Secret file"));
                    let (access, question) = sorted(&opening, source, title);
                    let counted = waiting.entry(access.id.clone()).or_insert_with(|| (Access { count: 0, ..access }, question));
                    counted.0.count += 1;
                }
                _ = write.tick() => self.keep(&mut waiting, &ask),
            }
        }
        self.keep(&mut waiting, &ask);
    }

    /// Writes what was collected, and puts what is new and not usual in line for the model.
    fn keep(&self, waiting: &mut HashMap<String, (Access, Value)>, ask: &mpsc::Sender<(Access, Value)>) {
        if waiting.is_empty() {
            return;
        }
        let (mut all, questions): (Vec<Access>, HashMap<String, Value>) =
            waiting.drain().map(|(id, (access, question))| (access, (id, question))).unzip();
        for access in all.iter_mut().filter(|a| a.level > 0) {
            if let Err(e) = tokio::task::block_in_place(|| self.store.weigh_access(access)) {
                guardian_log::warn!("what was accepted could not be read: {e}");
            }
        }
        match tokio::task::block_in_place(|| self.store.note_accesses(&all, now())) {
            Ok(new) => {
                for access in new {
                    if access.level == Level::Unusual as i64
                        && let Some(question) = questions.get(&access.id)
                    {
                        // A full line means that so much is new that the model would not keep up.
                        let _ = ask.try_send((access, question.clone()));
                    }
                }
            }
            Err(e) => guardian_log::warn!("what was seen could not be kept: {e}"),
        }
    }

    async fn ask_model(self: Arc<Self>, mut asked: mpsc::Receiver<(Access, Value)>, upstream: Upstream) {
        while let Some((access, question)) = asked.recv().await {
            if !self.is_on(MODEL) || !self.is_on(ON) {
                continue;
            }
            let day = now() / guardian_core::DAY;
            {
                let mut status = self.status();
                if status.asked.0 != day {
                    status.asked = (day, 0);
                }
                if status.asked.1 >= decider::MOST_A_DAY {
                    status.model_problem = Some("Asked often enough for today. The rest is listed without a score.".into());
                    continue;
                }
                status.asked.1 += 1;
            }
            let answer = tokio::time::timeout(PATIENCE, self.ask_once(&upstream, &question))
                .await
                .unwrap_or_else(|_| Err("OpenRouter did not answer in time".into()));
            match answer {
                Ok(score) => {
                    self.status().model_problem = None;
                    if let Err(e) = self.store.score_access(&access.id, score, score >= decider::THRESHOLD, now()) {
                        guardian_log::warn!("the answer of the model could not be kept: {e}");
                    }
                }
                Err(e) => {
                    let e = e.to_string();
                    guardian_log::warn!("the model was not asked: {e}");
                    self.status().model_problem = Some(e);
                }
            }
        }
    }

    async fn ask_once(&self, upstream: &Upstream, question: &Value) -> Result<f64, Error> {
        let key = self.keys.get(ACCOUNT)?.ok_or("There is no key. Enter your OpenRouter key.")?;
        let mut authorization = header::HeaderValue::from_bytes(&[b"Bearer ", &key[..]].concat())?;
        authorization.set_sensitive(true);
        let request = Request::post(format!("https://{}{}", decider::HOST, decider::PATH))
            .header(header::AUTHORIZATION, authorization)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes::Bytes::from(decider::request(question).to_string())))?;
        let response = upstream.send(request).await?;
        let status = response.status().as_u16();
        let body = Limited::new(response.into_body(), 64 * 1024).collect().await.map_err(|e| e.to_string())?.to_bytes();
        Ok(decider::answer(status, &body)?)
    }
}

/// One opening as a row, and what the model would be asked about it.
fn sorted(o: &Opening, source: &str, title: &str) -> (Access, Value) {
    let (level, why) = judge(o, source);
    let signer = match (o.apple, o.team.as_str()) {
        (true, _) => "Apple",
        (false, team) => team,
    };
    let line = |text: &str| text.chars().filter(|c| !c.is_control()).take(400).collect::<String>();
    let parents = line(&o.parents.join(" < "));
    let (program, file) = (line(&o.program), line(&o.file));
    let access = Access {
        id: format!("{program}\n{file}\n{}\n{}\n{signer}", o.wrote(), o.in_package),
        level: (level as i64).min(ALERT),
        program,
        file,
        signer: line(signer),
        who: accept::who(o).unwrap_or_default(),
        refused: accept::who(o).err().unwrap_or_default().into(),
        proof: i64::from(o.signed) + i64::from(o.sealed),
        parents,
        kind: title.to_owned(),
        wrote: o.wrote(),
        why: why.to_owned(),
        count: 1,
        ..Default::default()
    };
    (access, decider::state(o, title))
}

/// The home folders of the people of this Mac.
fn homes() -> Vec<PathBuf> {
    let users = fs::read_dir("/Users").into_iter().flatten().flatten();
    // People's accounts start here.
    users.map(|u| u.path()).filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && m.uid() >= 501)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoKey;
    impl Secrets for NoKey {
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>, Error> {
            Ok(None)
        }
        fn set(&self, _: &str, _: &[u8]) -> Result<(), Error> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<(), Error> {
            Ok(())
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn keeps_what_the_helper_says_and_lines_up_what_is_new_for_the_model() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("db")).unwrap());
        let watch = Arc::new(Watch::new(store.clone(), Box::new(NoKey)));
        let line = |program: &str| {
            json!({ "place": ".aws/credentials", "file": "~/.aws/credentials", "access": "read", "program": program, "apple": true, "parents": ["/bin/zsh"] })
                .to_string()
        };
        let said = [line("/bin/cat"), line("/bin/cat"), "not json".into(), line("/opt/homebrew/bin/aws")].join("\n") + "\n";
        let (ask, mut asked) = mpsc::channel(10);
        watch.follow(said.as_bytes(), ask).await;
        let all = store.accesses().unwrap();
        assert_eq!(all.len(), 1, "the tool of AWS is what is usual: {all:?}");
        assert_eq!((all[0].program.as_str(), all[0].count, all[0].kind.as_str(), all[0].signer.as_str()), ("/bin/cat", 2, "AWS", "Apple"));
        let (_, question) = asked.try_recv().unwrap();
        assert_eq!(question["program"], "cat");
        assert!(asked.try_recv().is_err(), "only what is not usual");
    }

    #[test]
    fn a_key_has_to_be_one_word() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&dir.path().join("db")).unwrap());
        let watch = Watch::new(store, Box::new(NoKey));
        let key = |k: &str| watch.set_key(Some(serde_json::from_value(json!(k)).unwrap()));
        assert!(key("sk-or-v1-abc").is_ok());
        assert!(key("two words").is_err() && key("a\nb").is_err());
        assert!(watch.set_key(None).is_ok());
    }
}

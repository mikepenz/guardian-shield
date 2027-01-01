//! What was reported in the last days, a day at a time: what concerns this Mac first, then the reports about packages,
//! how many malicious packages there were, what was put on the list of exploited problems, and what the feeds that are
//! turned on brought.

use super::{alerts, concerns, findings, is_exploited};
use guardian_core::{
    DAY, Store,
    advisory::{Problem, Severity, problems},
};
use guardian_proxy::Error;
use guardian_registry::{ALL, Ecosystem, by_id, exploited, news, news::Kind};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

/// Today and the six days before.
const BACK: i64 = 6;
/// The most rows of one day, the most urgent ones.
const ROWS: usize = 100;
/// Names of malicious packages that are shown for a count.
const NAMES: usize = 6;

pub struct Ask<'a> {
    pub eco: Option<&'a str>,
    pub all: bool,
    pub every: bool,
}

/// One package on one day.
#[derive(Clone)]
struct Row {
    eco: &'static dyn Ecosystem,
    package: String,
    advisory: String,
    summary: String,
    severity: Severity,
    exploited: bool,
    cves: Vec<String>,
    more: usize,
}

impl Row {
    fn urgency(&self) -> (bool, Severity) {
        (self.exploited, self.severity)
    }
}

#[derive(Default, Clone)]
struct Day {
    rows: HashMap<(&'static str, String), Row>,
    /// Reports that are rated too low to be shown.
    hidden: usize,
    malware: BTreeMap<&'static str, Vec<String>>,
    news: Vec<Value>,
}

pub fn feed(store: &Store, ask: &Ask, now: i64) -> Result<Value, Error> {
    let since = store.day(now, BACK)?;
    let used = ALL.iter().map(|e| Ok((e.id(), store.is_used(*e)?))).collect::<Result<HashMap<_, _>, Error>>()?;
    // A Mac that nothing was seen on yet has no ecosystems of its own, so it is shown everything.
    let all = ask.all || !used.values().any(|u| *u);
    let wanted = |id: &str| match ask.eco {
        Some(one) => one == id,
        None => all || used.get(id).copied().unwrap_or_default(),
    };
    let from = From {
        store: store.path().to_owned(),
        // Read before the reports are, so that what changes meanwhile is seen the next time.
        epoch: store.epoch(),
        since: since.clone(),
        wanted: ALL.iter().map(|e| e.id()).filter(|id| wanted(id)).collect(),
        every: ask.every,
        listed: store.exploited()?,
    };
    let mut days = (*reported(store, from)?).clone();
    // What the feeds brought belongs to no ecosystem either. What names a word of the list is shown whatever its rating,
    // as are leaked accounts, which have none.
    let rules = store.alert_rules()?;
    let mut listed_news = Vec::new();
    if ask.eco.is_none() {
        for n in store.news_since(&since)? {
            if alerts::named(&rules, &n).is_some() {
                listed_news.push(alerts::item(&rules, &n));
            }
            let day = days.entry(n.item.day.clone()).or_default();
            if ask.every || n.item.severity >= 3 || n.item.kind == Kind::Accounts {
                day.news.push(alerts::item(&rules, &n));
            } else {
                day.hidden += 1;
            }
        }
    }

    // What is on the list and has no row above. It has no ecosystem, so it is left out when one is chosen.
    let mut others: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if ask.eco.is_none() {
        let shown: HashSet<&str> = days.values().flat_map(|d| d.rows.values()).flat_map(|r| r.cves.iter().map(String::as_str)).collect();
        for e in store.exploited_since(&since)?.into_iter().filter(|e| !shown.contains(e.cve.as_str())) {
            others
                .entry(e.added.clone())
                .or_default()
                .push(json!({ "url": exploited::page(&e.cve), "cve": e.cve, "vendor": e.vendor, "product": e.product, "name": e.name }));
        }
    }

    let (you, older) = yours(store, ask, &since)?;
    let mut all_days: Vec<String> = days.keys().chain(others.keys()).cloned().collect();
    all_days.sort_unstable_by(|a, b| b.cmp(a));
    all_days.dedup();
    let out: Vec<Value> = all_days
        .into_iter()
        .map(|date| {
            let day = days.remove(&date).unwrap_or_default();
            let mut rows: Vec<Row> = day.rows.into_values().collect();
            rows.sort_by(|a, b| b.urgency().cmp(&a.urgency()).then_with(|| a.package.cmp(&b.package)));
            let more_rows = rows.len().saturating_sub(ROWS);
            rows.truncate(ROWS);
            let rows: Vec<_> = rows
                .into_iter()
                .map(|r| json!({ "ecosystem": r.eco.id(), "name": r.eco.name(), "package": r.package, "advisory": r.advisory, "summary": r.summary, "severity": r.severity, "exploited": r.exploited, "more": r.more }))
                .collect();
            let malware: Vec<_> = day
                .malware
                .into_iter()
                .map(|(id, mut names)| {
                    names.sort_unstable();
                    names.dedup();
                    let n = names.len();
                    names.truncate(NAMES);
                    json!({ "ecosystem": id, "name": by_id(id).map(|e| e.name()), "n": n, "some": names })
                })
                .collect();
            json!({ "day": date, "rows": rows, "not_shown": more_rows, "hidden": day.hidden, "malware": malware, "news": day.news, "exploited": others.remove(&date).unwrap_or_default() })
        })
        .collect();

    Ok(json!({
        "listed": listed_news, "words": rules.words, "feeds": news::ALL.iter().filter(|f| store.feed_on(**f).unwrap_or(false)).map(|f| json!({ "id": f.id(), "name": f.name() })).collect::<Vec<_>>(),
        "today": store.day(now, 0)?, "yesterday": store.day(now - DAY, 0)?, "all": all, "you": you, "older": older, "days": out,
        "checked": store.state("osv_checked")?.and_then(|t| t.parse::<i64>().ok()),
    }))
}

/// Everything that the reports of the last days are made into rows from.
#[derive(PartialEq)]
struct From {
    store: PathBuf,
    epoch: u64,
    since: String,
    wanted: Vec<&'static str>,
    every: bool,
    listed: HashSet<String>,
}

type Reported = Arc<BTreeMap<String, Day>>;

/// One for each way to ask: my ecosystems or all, and high ratings or all.
const KEPT: usize = 4;

/// What the reports say, without what is used here or what a feed brought. It is most of the work and only changes with
/// what it is made from, so it is kept until something of that changes. One asker at a time works it out.
fn reported(store: &Store, from: From) -> Result<Reported, Error> {
    static ANSWERS: LazyLock<Mutex<Vec<(From, Reported)>>> = LazyLock::new(Mutex::default);
    let mut kept = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, days)) = kept.iter().find(|(made, _)| *made == from) {
        return Ok(days.clone());
    }
    let days = Arc::new(read(store, &from)?);
    // What was made of older reports is of no use anymore.
    kept.retain(|(made, _)| made.store != from.store || (made.epoch, &made.since) == (from.epoch, &from.since));
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((from, days.clone()));
    Ok(days)
}

fn read(store: &Store, from: &From) -> Result<BTreeMap<String, Day>, Error> {
    let since = from.since.as_str();
    let mut days: BTreeMap<String, Day> = BTreeMap::new();
    let mut packages: HashSet<(&'static str, String)> = HashSet::new();
    for (eco, package, a) in store.published_since(since)? {
        let Some(eco) = by_id(&eco) else { continue };
        if !from.wanted.contains(&eco.id()) {
            continue;
        }
        if a.malware {
            days.entry(a.published).or_default().malware.entry(eco.id()).or_default().push(package);
        } else {
            packages.insert((eco.id(), package));
        }
    }
    for (id, package) in packages {
        let Some(eco) = by_id(id) else { continue };
        let records = store.reported_advisories(eco, &package)?;
        for p in problems(eco, &records, "") {
            // Also older problems of the package are here. A malicious one is counted above.
            if p.malware() || p.published() < since {
                continue;
            }
            let day = days.entry(p.published().to_owned()).or_default();
            let row = row(eco, &package, &p, &from.listed);
            if !from.every && !row.exploited && row.severity < Severity::High {
                day.hidden += 1;
                continue;
            }
            match day.rows.entry((id, package.clone())) {
                std::collections::hash_map::Entry::Vacant(free) => {
                    free.insert(row);
                }
                std::collections::hash_map::Entry::Occupied(mut kept) => {
                    let more = kept.get().more + 1;
                    if row.urgency() > kept.get().urgency() {
                        kept.insert(row);
                    }
                    kept.get_mut().more = more;
                }
            }
        }
    }
    Ok(days)
}

fn row(eco: &'static dyn Ecosystem, package: &str, p: &Problem, listed: &HashSet<String>) -> Row {
    Row {
        eco,
        package: package.to_owned(),
        advisory: p.id().to_owned(),
        summary: p.summary().to_owned(),
        severity: p.severity(),
        exploited: is_exploited(p, listed),
        cves: p.cves().into_iter().map(str::to_owned).collect(),
        more: 0,
    }
}

/// The problems of what is used here that are news, whatever their rating, and how many older ones there are. News is
/// a report of the last days, or one that was put on the list of exploited problems in them.
fn yours(store: &Store, ask: &Ask, since: &str) -> Result<(Vec<Value>, usize), Error> {
    let aside = store.archived()?;
    let listed: HashSet<String> = store.exploited_since(since)?.into_iter().map(|e| e.cve).collect();
    let (mut new, mut older) = (Vec::new(), 0);
    for f in findings(store, None)? {
        let Some(eco) = by_id(f.ecosystem) else { continue };
        if ask.eco.is_some_and(|one| one != f.ecosystem) || !(f.malware || concerns(&f.projects, &aside)) {
            continue;
        }
        let records = store.reported_advisories(eco, &f.package)?;
        let Some(p) = problems(eco, &records, &f.version).into_iter().find(|p| p.id() == f.advisory) else { continue };
        if p.published() >= since || f.ids.iter().any(|id| listed.contains(id)) {
            new.push(json!({ "ecosystem": f.ecosystem, "name": eco.name(), "package": f.package, "version": f.version, "advisory": f.advisory, "summary": p.summary(),
                "severity": f.severity, "malware": f.malware, "exploited": f.exploited, "fixed_in": f.fixed_in, "projects": f.projects }));
        } else {
            older += 1;
        }
    }
    Ok((new, older))
}

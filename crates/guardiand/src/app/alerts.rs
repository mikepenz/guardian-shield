//! What a person wants to be told about, of what the feeds bring: things that name a word of their list, rated high
//! enough for the list, and anything rated high enough on its own.

use guardian_core::{
    Store,
    advisory::Severity,
    store::{AlertRules, News},
};
use guardian_proxy::Error;
use guardian_registry::news::{self, Kind};
use serde_json::{Value, json};

/// Words of one list, and the longest of them.
const MOST: usize = 50;
const LONGEST: usize = 40;
/// How many of the items that would have been told are shown as examples.
const EXAMPLES: usize = 7;

/// The first word of the list that the item names, as a word of its own.
pub fn named<'a>(rules: &'a AlertRules, n: &News) -> Option<&'a str> {
    let i = &n.item;
    // The short text of leaked accounts starts with the address of the service. Other short texts name too much.
    let address = if i.kind == Kind::Accounts { i.summary.split(':').next().unwrap_or_default() } else { "" };
    let text = format!("{} \n {} \n {address}", i.subject, i.title).to_lowercase();
    rules.words.iter().map(String::as_str).find(|w| {
        let word = w.to_lowercase();
        let apart = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
        text.match_indices(&word).any(|(at, _)| apart(text[..at].chars().next_back()) && apart(text[at + word.len()..].chars().next()))
    })
}

pub fn tells(rules: &AlertRules, n: &News) -> bool {
    let severity = n.item.severity;
    // Leaked accounts have no rating, so only the list can name them.
    let listed = named(rules, n).is_some() && (n.item.kind == Kind::Accounts || severity >= rules.list_min);
    listed || rules.rest_min > 0 && severity >= rules.rest_min
}

pub fn severity(rating: u8) -> Severity {
    [Severity::Unknown, Severity::Low, Severity::Medium, Severity::High, Severity::Critical][usize::from(rating.min(4))]
}

/// One item as the app gets it.
pub fn item(rules: &AlertRules, n: &News) -> Value {
    let i = &n.item;
    let feed = news::by_id(&n.feed);
    json!({ "feed": n.feed, "source": feed.map(|f| f.name()), "kind": i.kind.id(), "key": i.key, "day": i.day, "severity": severity(i.severity),
        "subject": i.subject, "title": i.title, "summary": i.summary, "url": feed.map(|f| f.page(&i.key)), "listed": named(rules, n) })
}

/// Words as they are kept: trimmed, one line each, none twice.
pub fn tidy(words: &[String]) -> Result<Vec<String>, Error> {
    let mut all: Vec<String> = Vec::new();
    for word in words {
        let word: String = word.trim().chars().filter(|c| !c.is_control()).collect();
        if word.chars().count() < 2 || word.chars().count() > LONGEST {
            return Err("A word of your list has 2 to 40 characters".into());
        }
        if !all.iter().any(|w| w.eq_ignore_ascii_case(&word)) {
            all.push(word);
        }
    }
    if all.len() > MOST {
        return Err("The list holds 50 words".into());
    }
    Ok(all)
}

/// The feeds, the rules, and what the rules would have told in the last seven days.
pub fn alerts(store: &Store, now: i64) -> Result<Value, Error> {
    let rules = store.alert_rules()?;
    let feeds = news::ALL
        .iter()
        .map(|f| {
            // It is set back after a failed try, so it says a time only once something came.
            let checked = store.state(&format!("news_loaded:{}", f.id()))?.and(store.state(&format!("news_at:{}", f.id()))?);
            Ok(json!({ "id": f.id(), "name": f.name(), "what": f.what(), "on": store.feed_on(*f)?, "checked": checked.and_then(|t| t.parse::<i64>().ok()) }))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let told: Vec<_> = store.news_since(&store.day(now, 6)?)?.into_iter().filter(|n| tells(&rules, n)).collect();
    Ok(json!({ "feeds": feeds, "words": rules.words, "list_min": rules.list_min, "rest_min": rules.rest_min,
        "total": told.len(), "examples": told.iter().take(EXAMPLES).map(|n| item(&rules, n)).collect::<Vec<_>>() }))
}

/// What is to be notified of since a moment: what was first seen after it and is still recent.
pub fn since(store: &Store, since: i64, now: i64) -> Result<Vec<Value>, Error> {
    let rules = store.alert_rules()?;
    let mut all: Vec<_> = store.news_since(&store.day(now, 3)?)?.into_iter().filter(|n| n.seen > since && tells(&rules, n)).collect();
    all.sort_by_key(|n| std::cmp::Reverse(n.item.severity));
    Ok(all.iter().map(|n| item(&rules, n)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::news::Item;

    fn of(kind: Kind, severity: u8, subject: &str, title: &str, summary: &str) -> News {
        let item = Item {
            key: "k".into(),
            kind,
            day: "2026-12-31".into(),
            severity,
            subject: subject.into(),
            title: title.into(),
            summary: summary.into(),
            cves: vec![],
        };
        News { feed: "pwnwatch".into(), item, seen: 1 }
    }

    #[test]
    fn tells_what_the_list_or_the_rating_asks_for() {
        let rules =
            |words: &[&str], list_min, rest_min| AlertRules { words: words.iter().map(|w| (*w).to_owned()).collect(), list_min, rest_min };
        let apache = of(Kind::Software, 2, "Apache Karaf", "Shell is open", "");
        let other = of(Kind::Software, 4, "Relay", "Apachelike server, snpm tool", "Mentions Apache and npm");
        // Only the list: any rating of what is on it, and nothing else.
        let only = rules(&["apache", "npm"], 0, 0);
        assert_eq!((named(&only, &apache), tells(&only, &apache)), (Some("apache"), true));
        assert_eq!((named(&only, &other), tells(&only, &other)), (None, false));
        // The list and a rating.
        assert!(!tells(&rules(&["Apache"], 3, 0), &apache));
        assert!(tells(&rules(&["Apache"], 3, 4), &other));
        // Only the rating, with an empty list.
        assert!(tells(&rules(&[], 3, 3), &other) && !tells(&rules(&[], 3, 3), &apache));
        // Accounts have no rating: only the list names them, also by their address.
        let leaked = of(Kind::Accounts, 0, "Vail Resorts", "9 accounts leaked", "vail.com: passwords of github users");
        assert!(tells(&rules(&["vail.com"], 4, 0), &leaked));
        assert!(!tells(&rules(&["github"], 0, 0), &leaked) && !tells(&rules(&[], 0, 3), &leaked));
    }

    #[test]
    fn keeps_the_list_tidy() {
        let words = |all: &[&str]| tidy(&all.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>());
        assert_eq!(words(&[" Apache ", "apache", "Git\nHub"]).unwrap(), ["Apache", "GitHub"]);
        assert!(words(&["a"]).is_err() && words(&[""]).is_err());
    }
}

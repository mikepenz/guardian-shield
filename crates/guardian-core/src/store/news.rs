//! What the feeds that a person turned on brought, and what that person wants to be told about.

use super::{Result, Store, lock, writing};
use guardian_registry::news::{Feed, Item, Kind};
use rusqlite::params;
use std::collections::HashMap;

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS news(feed TEXT, key TEXT, kind TEXT, day TEXT, severity INTEGER,
    subject TEXT, title TEXT, summary TEXT, cves TEXT, seen INTEGER, PRIMARY KEY(feed, key)) WITHOUT ROWID;";

/// How many days an item is kept.
const DAYS: i64 = 30;
const LIST_MIN: &str = "alert_list";
const REST_MIN: &str = "alert_rest";
const WORDS: &str = "alert_words";

#[derive(Debug, Clone)]
pub struct News {
    pub feed: String,
    pub item: Item,
    /// When this Mac first saw it, or 0 for what was there when the feed was turned on.
    pub seen: i64,
}

/// What a person wants to be told about.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertRules {
    /// Names of services and products, or any other words.
    pub words: Vec<String>,
    /// The lowest rating, from 0 for any to 4 for critical, at which something with one of the words is told.
    pub list_min: u8,
    /// The lowest rating at which anything is told. 0 is never.
    pub rest_min: u8,
}

impl Store {
    pub fn feed_on(&self, feed: &dyn Feed) -> Result<bool> {
        Ok(self.setting(&format!("feed:{}", feed.id()))?.is_some_and(|v| v != 0))
    }

    /// Notes when a feed was asked, unless it was turned off meanwhile.
    pub fn news_asked(&self, feed: &dyn Feed, at: i64) -> Result<()> {
        let c = lock(&self.write);
        c.execute(
            "INSERT OR REPLACE INTO state SELECT 'news_at:' || ?1, ?2 FROM setting WHERE key = 'feed:' || ?1 AND value != 0",
            params![feed.id(), at.to_string()],
        )?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Replaces what one feed brought, keeping when each item was first seen, and notes which version of its list that
    /// was. Does nothing if the feed was turned off meanwhile.
    pub fn set_news(&self, feed: &dyn Feed, items: &[Item], version: &str, now: i64) -> Result<()> {
        let since = self.day(now, DAYS)?;
        let (id, loaded) = (feed.id(), format!("news_loaded:{}", feed.id()));
        // The first load is not news, or turning a feed on would tell about a month at once.
        let new = if self.state(&loaded)?.is_some() { now } else { 0 };
        let c = lock(&self.write);
        let tx = writing(&c)?;
        let on: i64 = tx.query_row("SELECT COUNT(*) FROM setting WHERE key = 'feed:' || ? AND value != 0", [id], |r| r.get(0))?;
        if on == 0 {
            return Ok(());
        }
        let seen: HashMap<String, i64> = tx
            .prepare_cached("SELECT key, seen FROM news WHERE feed=?")?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        tx.execute("DELETE FROM news WHERE feed=?", [id])?;
        for i in items.iter().filter(|i| i.day >= since) {
            tx.prepare_cached("INSERT OR REPLACE INTO news VALUES(?,?,?,?,?,?,?,?,?,?)")?.execute(params![
                id,
                i.key,
                i.kind.id(),
                i.day,
                i.severity,
                i.subject,
                i.title,
                i.summary,
                i.cves.join(" "),
                seen.get(&i.key).copied().unwrap_or(new)
            ])?;
        }
        tx.execute("INSERT OR REPLACE INTO state VALUES(?, '1')", [&loaded])?;
        tx.execute("INSERT OR REPLACE INTO state VALUES(?, ?)", params![format!("news_etag:{id}"), version])?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Forgets everything of a feed, and that it was ever asked.
    pub fn clear_news(&self, feed: &dyn Feed) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        tx.execute("DELETE FROM news WHERE feed=?", [feed.id()])?;
        for key in ["news_loaded", "news_at", "news_etag"] {
            tx.execute("DELETE FROM state WHERE key = ?", [format!("{key}:{}", feed.id())])?;
        }
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// What happened on the day `since` or later, the newest and then the worst first.
    pub fn news_since(&self, since: &str) -> Result<Vec<News>> {
        self.query(
            "SELECT feed, key, kind, day, severity, subject, title, summary, cves, seen FROM news WHERE day >= ?
             ORDER BY day DESC, severity DESC, subject, key",
            [since],
            |r| {
                Ok(News {
                    feed: r.get(0)?,
                    item: Item {
                        key: r.get(1)?,
                        kind: Kind::by_id(r.get_ref(2)?.as_str()?).unwrap_or(Kind::Software),
                        day: r.get(3)?,
                        severity: r.get(4)?,
                        subject: r.get(5)?,
                        title: r.get(6)?,
                        summary: r.get(7)?,
                        cves: r.get_ref(8)?.as_str()?.split_whitespace().map(str::to_owned).collect(),
                    },
                    seen: r.get(9)?,
                })
            },
        )
    }

    /// Without any choice, nothing is told: there are no words, and the rest is never.
    pub fn alert_rules(&self) -> Result<AlertRules> {
        let level = |key, usual: i64| -> Result<u8> { Ok(self.setting(key)?.unwrap_or(usual).clamp(0, 4) as u8) };
        let words = self.state(WORDS)?.unwrap_or_default().lines().map(str::to_owned).collect();
        Ok(AlertRules { words, list_min: level(LIST_MIN, 3)?, rest_min: level(REST_MIN, 0)? })
    }

    pub fn set_alert_words(&self, words: &[String]) -> Result<()> {
        self.set_state(WORDS, &words.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::news::by_id;

    fn item(key: &str, day: &str) -> Item {
        Item {
            key: key.into(),
            kind: Kind::Breach,
            day: day.into(),
            severity: 3,
            subject: "Acme".into(),
            title: "Taken".into(),
            summary: String::new(),
            cves: vec!["CVE-2026-1000".into()],
        }
    }

    #[test]
    fn only_what_comes_after_the_first_load_is_news() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).unwrap();
        let feed = by_id("pwnwatch").unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let today = store.day(now, 0).unwrap();
        let seen = || store.news_since("2000-01-01").unwrap().into_iter().map(|n| (n.item.key, n.seen)).collect::<Vec<_>>();

        // Turned off, nothing is kept.
        store.set_news(feed, &[item("a", &today)], "v", now).unwrap();
        assert!(seen().is_empty());

        store.set("feed:pwnwatch", 1).unwrap();
        store.set_news(feed, &[item("a", &today), item("old", "2000-01-01")], "v", now).unwrap();
        assert_eq!(seen(), [("a".to_owned(), 0)]);
        store.set_news(feed, &[item("a", &today), item("b", &today)], "v", now + 5).unwrap();
        assert_eq!(seen(), [("a".to_owned(), 0), ("b".to_owned(), now + 5)]);
        assert_eq!(store.news_since(&today).unwrap()[0].item, item("a", &today));

        store.clear_news(feed).unwrap();
        assert!(seen().is_empty());

        assert_eq!(store.alert_rules().unwrap(), AlertRules { words: vec![], list_min: 3, rest_min: 0 });
        store.set_alert_words(&["Apache".into(), "npm".into()]).unwrap();
        store.set("alert_rest", 4).unwrap();
        let rules = store.alert_rules().unwrap();
        assert_eq!((rules.words.len(), rules.rest_min), (2, 4));
    }
}

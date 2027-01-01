//! What was published lately: the reports of the last days, and the descriptions of them. Older descriptions are not
//! kept, as all of them together are large.

use super::{Result, Store, advisories};
use crate::Advisory;
use guardian_registry::{Ecosystem, exploited::Exploited};
use rusqlite::{Connection, OptionalExtension, params};

/// The index holds only records that say when they were published.
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS report(id TEXT PRIMARY KEY, day TEXT, text TEXT) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS advisory_published ON advisory(json_extract(data,'$.p')) WHERE json_extract(data,'$.p') IS NOT NULL;";

/// How many days a description is kept after the report was published.
const TEXT_DAYS: i64 = 14;

/// Stores descriptions and drops those that became old.
pub(super) fn keep_texts<'a>(c: &Connection, since: &str, texts: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> Result<()> {
    let mut insert = c.prepare_cached("INSERT OR REPLACE INTO report VALUES(?,?,?)")?;
    for (id, day, text) in texts {
        insert.execute(params![id, day, text])?;
    }
    c.prepare_cached("DELETE FROM report WHERE day < ?")?.execute([since])?;
    Ok(())
}

impl Store {
    /// The day `back` days before `now`, such as `2026-12-31`, in the time zone of the reports (UTC).
    pub fn day(&self, now: i64, back: i64) -> Result<String> {
        self.reports.get().query_row("SELECT date(?1, 'unixepoch', '-' || ?2 || ' days')", [now, back], |r| r.get(0))
    }

    /// The first day of which descriptions are kept.
    pub fn text_since(&self) -> Result<String> {
        self.reports.get().query_row("SELECT date('now', '-' || ?1 || ' days')", [TEXT_DAYS], |r| r.get(0))
    }

    /// Every record that was published on the day `since` or later, with the ecosystem and package it is about.
    pub fn published_since(&self, since: &str) -> Result<Vec<(String, String, Advisory)>> {
        let c = self.reports.get();
        let mut q = c.prepare_cached(
            "SELECT eco, package, id, data FROM advisory WHERE json_extract(data,'$.p') IS NOT NULL AND json_extract(data,'$.p') >= ?",
        )?;
        q.query_map([since], |r| {
            let mut a: Advisory = serde_json::from_str(r.get_ref(3)?.as_str()?)
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, e.into()))?;
            a.id = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, a))
        })?
        .collect()
    }

    /// What [`Store::advisories`] tells, for a report that asks about many packages: it does not take the connection that
    /// downloads are decided on.
    pub fn reported_advisories(&self, eco: &dyn Ecosystem, package: &str) -> Result<Vec<Advisory>> {
        advisories(&self.reports.get(), eco.id(), package)
    }

    /// The description of a report, if it is new enough to be kept.
    pub fn report_text(&self, id: &str) -> Result<Option<String>> {
        self.reports.get().prepare_cached("SELECT text FROM report WHERE id=?")?.query_row([id], |r| r.get(0)).optional()
    }

    /// What was put on the list of exploited problems on the day `since` or later, the newest first.
    pub fn exploited_since(&self, since: &str) -> Result<Vec<Exploited>> {
        self.query("SELECT cve, added, vendor, product, name FROM exploited WHERE added >= ? ORDER BY added DESC, cve DESC", [since], |r| {
            Ok(Exploited { cve: r.get(0)?, added: r.get(1)?, vendor: r.get(2)?, product: r.get(3)?, name: r.get(4)? })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisory::parse_since;

    fn record(id: &str, published: &str) -> crate::advisory::Parsed {
        let body = format!(
            r#"{{"id":"{id}","published":"{published}T10:00:00Z","details":"What happens","affected":[{{"package":{{"ecosystem":"npm","name":"a"}}}}]}}"#
        );
        parse_since(body.as_bytes(), "2000-01-01").unwrap()
    }

    #[test]
    fn finds_what_is_new_and_forgets_old_descriptions() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let today = store.day(now, 0).unwrap();
        store.update_advisories(&[record("GHSA-new", &today), record("GHSA-old", "2020-01-01")]).unwrap();
        let ids = |since: &str| store.published_since(since).unwrap().into_iter().map(|(_, _, a)| a.id).collect::<Vec<_>>();
        assert_eq!(ids(&today), ["GHSA-new"]);
        assert_eq!(store.report_text("GHSA-new").unwrap().as_deref(), Some("What happens"));
        // Too old for its description to be kept, though the report itself stays.
        assert_eq!(store.report_text("GHSA-old").unwrap(), None);
        assert_eq!(ids("2000-01-01").len(), 2);
        assert_eq!(store.day(86_400 * 3, 1).unwrap(), "1970-01-03");
    }
}

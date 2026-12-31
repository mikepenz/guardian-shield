//! pwn.watch keeps one file with every incident it knows, of all its kinds. Its terms allow asking for its public feeds
//! at reasonable intervals. Its summaries are its own and not the advisory of a vendor, which the app says where it shows
//! them.

use super::{Feed, Item, Kind, LINE, SUMMARY, is_key, short};
use crate::exploited::{is_cve, is_day};
use serde::Deserialize;

pub struct PwnWatch;

#[derive(Deserialize)]
struct List {
    incidents: Vec<Entry>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Entry {
    slug: String,
    title: String,
    category: String,
    severity: Option<String>,
    product: Option<String>,
    summary: Option<String>,
    started_at: Option<String>,
    cve_ids: Vec<String>,
    is_example: bool,
}

impl Feed for PwnWatch {
    fn id(&self) -> &'static str {
        "pwnwatch"
    }
    fn name(&self) -> &'static str {
        "pwn.watch"
    }
    fn what(&self) -> &'static str {
        "Attacks, breaches and problems in software people run. Asked for every hour."
    }
    fn url(&self) -> &'static str {
        "https://pwn.watch/incidents.json"
    }
    fn interval(&self) -> i64 {
        3600
    }

    fn parse(&self, body: &[u8]) -> Option<Vec<Item>> {
        let list: List = serde_json::from_slice(body).ok()?;
        let all: Vec<_> = list
            .incidents
            .into_iter()
            .filter_map(|e| {
                let kind = match e.category.as_str() {
                    "patch" => Kind::Software,
                    "breach" => Kind::Breach,
                    "supply-chain" => Kind::SupplyChain,
                    _ => return None,
                };
                let day = e.started_at.filter(|d| is_day(d))?;
                let severity = match e.severity.as_deref() {
                    Some("critical") => 4,
                    Some("high") => 3,
                    Some("medium") => 2,
                    Some("low") => 1,
                    _ => 0,
                };
                let title = short(&e.title, LINE);
                let subject = short(e.product.as_deref().unwrap_or_default(), LINE);
                (!e.is_example && is_key(&e.slug) && !title.is_empty()).then(|| Item {
                    key: e.slug,
                    kind,
                    day,
                    severity,
                    subject: if subject.is_empty() { title.clone() } else { subject },
                    title,
                    summary: short(e.summary.as_deref().unwrap_or_default(), SUMMARY),
                    cves: e.cve_ids.into_iter().filter(|c| is_cve(c)).take(20).collect(),
                })
            })
            .collect();
        (!all.is_empty()).then_some(all)
    }

    fn page(&self, key: &str) -> String {
        crate::address("https://pwn.watch/i", &[key])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_kind_and_takes_no_address_from_the_list() {
        let body = br#"{"site":"x","incidents":[
            {"slug":"a-cve-2026-1","url":"https://evil.example","title":"Bad\nthing","category":"patch","severity":"critical","product":"Relay","summary":"Short","startedAt":"2026-12-31","cveIds":["CVE-2026-1000","nope"],"isExample":false},
            {"slug":"b","title":"Data taken","category":"breach","severity":"unknown","product":"","startedAt":"2026-12-30"},
            {"slug":"c","title":"Package hijacked","category":"supply-chain","severity":"high","startedAt":"2026-12-29"},
            {"slug":"../d","title":"Odd key","category":"breach","startedAt":"2026-12-29"},
            {"slug":"e","title":"Made up","category":"breach","startedAt":"2026-12-29","isExample":true},
            {"slug":"f","title":"No day","category":"breach"}]}"#;
        let all = PwnWatch.parse(body).unwrap();
        assert_eq!(
            all.iter().map(|i| (i.key.as_str(), i.kind, i.severity)).collect::<Vec<_>>(),
            [("a-cve-2026-1", Kind::Software, 4), ("b", Kind::Breach, 0), ("c", Kind::SupplyChain, 3)]
        );
        assert_eq!((all[0].title.as_str(), all[0].subject.as_str(), all[0].cves.len()), ("Bad thing", "Relay", 1));
        assert_eq!(all[1].subject, "Data taken");
        assert_eq!(PwnWatch.page("a-cve-2026-1"), "https://pwn.watch/i/a-cve-2026-1");
        assert_eq!(PwnWatch.parse(b"<html>"), None);
        assert_eq!(PwnWatch.parse(br#"{"incidents":[]}"#), None);
    }
}

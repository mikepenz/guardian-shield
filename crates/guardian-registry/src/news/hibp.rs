//! Have I Been Pwned lists the services whose accounts were leaked. The list is public, under CC BY 4.0, which asks for
//! its name and a link wherever it is shown. It says nothing about single accounts, and nothing is asked about any.

use super::{Feed, Item, Kind, LINE, SUMMARY, is_key, short};
use crate::exploited::is_day;
use serde::Deserialize;

pub struct Hibp;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct Entry {
    name: String,
    title: String,
    domain: String,
    added_date: String,
    pwn_count: u64,
    data_classes: Vec<String>,
    is_fabricated: bool,
    is_sensitive: bool,
    is_retired: bool,
    is_spam_list: bool,
}

impl Feed for Hibp {
    fn id(&self) -> &'static str {
        "hibp"
    }
    fn name(&self) -> &'static str {
        "Have I Been Pwned"
    }
    fn what(&self) -> &'static str {
        "Services whose accounts were leaked. Asked for once a day."
    }
    fn url(&self) -> &'static str {
        "https://haveibeenpwned.com/api/v3/breaches"
    }
    // It names no version of its list, but it does tell the breach that was added last, in under 1 KB.
    fn latest(&self) -> Option<&'static str> {
        Some("https://haveibeenpwned.com/api/v3/latestbreach")
    }
    fn interval(&self) -> i64 {
        86_400
    }

    fn parse(&self, body: &[u8]) -> Option<Vec<Item>> {
        let list: Vec<Entry> = serde_json::from_slice(body).ok()?;
        let all: Vec<_> = list
            .into_iter()
            .filter(|e| !(e.is_fabricated || e.is_sensitive || e.is_retired || e.is_spam_list))
            .filter_map(|e| {
                let day = e.added_date.get(..10).filter(|d| is_day(d))?.to_owned();
                let subject = short(&e.title, LINE);
                let what = e.data_classes.iter().take(8).map(|c| c.to_lowercase()).collect::<Vec<_>>().join(", ");
                let title = format!("{} accounts leaked", grouped(e.pwn_count));
                (is_key(&e.name) && !subject.is_empty()).then(|| Item {
                    key: e.name,
                    kind: Kind::Accounts,
                    day,
                    severity: 0,
                    // The domain lets a list of services find it by address too.
                    summary: short(
                        &[e.domain.as_str(), &what].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(": "),
                        SUMMARY,
                    ),
                    subject,
                    title,
                    cves: Vec::new(),
                })
            })
            .collect();
        (!all.is_empty()).then_some(all)
    }

    fn page(&self, key: &str) -> String {
        crate::address("https://haveibeenpwned.com/Breach", &[key])
    }
}

/// A number with a comma between each three digits.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_breaches_and_leaves_out_what_is_no_real_one() {
        let body = br#"[{"Name":"Acme","Title":"Acme Cloud","Domain":"acme.example","AddedDate":"2026-12-30T10:00:00Z","PwnCount":8945406,"DataClasses":["Email addresses","Passwords"]},
            {"Name":"Spam","Title":"Spam","AddedDate":"2026-12-30T10:00:00Z","IsSpamList":true},
            {"Name":"Odd/name","Title":"Odd","AddedDate":"2026-12-30T10:00:00Z"}]"#;
        let all = Hibp.parse(body).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].subject.as_str(), all[0].title.as_str(), all[0].day.as_str()),
            ("Acme Cloud", "8,945,406 accounts leaked", "2026-12-30")
        );
        assert_eq!(all[0].summary, "acme.example: email addresses, passwords");
        assert_eq!((grouped(0), grouped(1000)), ("0".to_owned(), "1,000".to_owned()));
        assert_eq!(Hibp.page("Acme"), "https://haveibeenpwned.com/Breach/Acme");
        assert_eq!(Hibp.parse(b"{}"), None);
    }
}

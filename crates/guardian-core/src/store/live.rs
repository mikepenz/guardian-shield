//! What is coming through right now. It lives in memory only, is worked out from every download as it is recorded, and
//! never reads the database: a window can ask for it every second.

use super::Event;
use serde::Serialize;
use std::{collections::VecDeque, sync::Mutex};

/// How many seconds are kept.
pub const SECONDS: usize = 120;
/// How many of the latest downloads are kept.
pub const RECENT: usize = 12;

/// What an event counts as, the same as in the figures of the statistics. Nothing for what is not a download, and for
/// a version that is only held back, which the listing of a package says for every version of it.
fn kind(result: &str) -> Option<Kind> {
    match result {
        "ok" | "warn" => Some(Kind::Checked),
        "too-new" | "unknown-date" | "unsigned" | "other-signer" => Some(Kind::Waited),
        "untrusted" | super::HELD => None,
        _ => Some(Kind::Blocked),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Checked,
    Waited,
    Blocked,
}

#[derive(Clone, Copy, Default, Serialize, Debug, PartialEq, Eq)]
pub struct Second {
    pub checked: u32,
    pub waited: u32,
    pub blocked: u32,
    pub bytes: u64,
}

#[derive(Clone, Serialize, Debug)]
pub struct Recent {
    /// Goes up with every download, so that a window can tell which ones it has seen.
    pub n: u64,
    pub at: i64,
    pub ecosystem: &'static str,
    pub package: String,
    pub version: String,
    pub result: &'static str,
    pub project: String,
    pub tool: String,
    pub bytes: i64,
}

/// The last two minutes, second by second, oldest first and ending with the second asked about, and the latest downloads,
/// newest first.
#[derive(Serialize, Debug)]
pub struct Snapshot {
    pub now: i64,
    pub seconds: Vec<Second>,
    pub recent: Vec<Recent>,
}

#[derive(Default)]
struct Inner {
    /// A second has its place by its number. What a place holds from another turn is stale, and `stamp` tells.
    slots: Vec<(i64, Second)>,
    recent: VecDeque<Recent>,
    n: u64,
}

#[derive(Default)]
pub struct Live(Mutex<Inner>);

impl Live {
    pub fn note(&self, e: &Event) {
        let Some(kind) = kind(e.result) else { return };
        let mut inner = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if inner.slots.is_empty() {
            inner.slots = vec![(i64::MIN, Second::default()); SECONDS];
        }
        let (stamp, slot) = &mut inner.slots[e.at.rem_euclid(SECONDS as i64) as usize];
        // A place that holds a later second keeps it. What is older than two minutes is of no use here.
        if *stamp <= e.at {
            if *stamp != e.at {
                (*stamp, *slot) = (e.at, Second::default());
            }
            match kind {
                Kind::Checked => slot.checked += 1,
                Kind::Waited => slot.waited += 1,
                Kind::Blocked => slot.blocked += 1,
            }
            slot.bytes += e.bytes.max(0) as u64;
        }
        inner.n += 1;
        let n = inner.n;
        inner.recent.push_front(Recent {
            n,
            at: e.at,
            ecosystem: e.eco,
            package: e.package.clone(),
            version: e.version.clone(),
            result: e.result,
            project: e.project.clone(),
            tool: e.tool.clone(),
            bytes: e.bytes,
        });
        inner.recent.truncate(RECENT);
    }

    pub fn look(&self, now: i64) -> Snapshot {
        let inner = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let seconds = (0..SECONDS as i64)
            .map(|i| {
                let at = now - (SECONDS as i64 - 1) + i;
                inner
                    .slots
                    .get(at.rem_euclid(SECONDS as i64) as usize)
                    .filter(|(stamp, _)| *stamp == at)
                    .map_or_else(Second::default, |s| s.1)
            })
            .collect();
        Snapshot { now, seconds, recent: inner.recent.iter().cloned().collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64, result: &'static str, bytes: i64) -> Event {
        Event {
            at,
            eco: "npm",
            package: "a".into(),
            version: "1.0.0".into(),
            result,
            project: "/p".into(),
            tool: "npm".into(),
            bytes,
            ..Default::default()
        }
    }

    #[test]
    fn seconds_are_counted_in_their_own_place_and_old_ones_fall_out() {
        let live = Live::default();
        for e in
            [event(1000, "ok", 10), event(1000, "warn", 5), event(1001, "too-new", 0), event(1002, "malware", 0), event(1002, "denied", 0)]
        {
            live.note(&e);
        }
        let look = live.look(1002);
        assert_eq!(look.seconds.len(), SECONDS);
        let last = &look.seconds[SECONDS - 3..];
        assert_eq!(last[0], Second { checked: 2, bytes: 15, ..Default::default() });
        assert_eq!(last[1], Second { waited: 1, ..Default::default() });
        assert_eq!(last[2], Second { blocked: 2, ..Default::default() });
        assert!(look.seconds[..SECONDS - 3].iter().all(|s| *s == Second::default()));
        // The same place, a whole turn later, is another second.
        let later = live.look(1002 + SECONDS as i64);
        assert!(later.seconds.iter().all(|s| *s == Second::default()), "nothing of two minutes ago is counted now");
        live.note(&event(1000 + SECONDS as i64, "ok", 1));
        assert_eq!(live.look(1000 + SECONDS as i64).seconds[SECONDS - 1].checked, 1);
        assert_eq!(
            live.look(1000 + SECONDS as i64).seconds.iter().map(|s| s.checked).sum::<u32>(),
            1,
            "the old second in that place is gone"
        );
        // A late one from the old turn does not wipe the new second.
        live.note(&event(1000, "ok", 1));
        assert_eq!(live.look(1000 + SECONDS as i64).seconds[SECONDS - 1].checked, 1);
    }

    #[test]
    fn what_is_only_held_back_or_not_trusted_is_no_download() {
        let live = Live::default();
        for result in [super::super::HELD, "untrusted"] {
            live.note(&event(50, result, 9));
        }
        let look = live.look(50);
        assert!(look.seconds.iter().all(|s| *s == Second::default()) && look.recent.is_empty());
    }

    #[test]
    fn the_latest_downloads_come_newest_first_and_a_window_can_tell_which_it_has_seen() {
        let live = Live::default();
        for i in 0..(RECENT as i64 + 5) {
            live.note(&Event { package: format!("p{i}"), ..event(100 + i, "ok", 1) });
        }
        let look = live.look(200);
        assert_eq!(look.recent.len(), RECENT);
        assert_eq!(look.recent[0].package, format!("p{}", RECENT + 4));
        assert!(look.recent.windows(2).all(|w| w[0].n == w[1].n + 1));
    }

    /// Whatever the statistics count as checked, waited or blocked, so does this.
    #[test]
    fn it_counts_as_the_statistics_do() {
        for (result, wanted) in [
            ("ok", "checked"),
            ("warn", "checked"),
            ("too-new", "waited"),
            ("unknown-date", "waited"),
            ("unsigned", "waited"),
            ("other-signer", "waited"),
            ("malware", "blocked"),
            ("vulnerable", "blocked"),
            ("bad-signature", "blocked"),
            ("insecure", "blocked"),
            ("denied", "blocked"),
        ] {
            let live = Live::default();
            live.note(&event(7, result, 0));
            let s = live.look(7).seconds[SECONDS - 1];
            let got =
                [("checked", s.checked), ("waited", s.waited), ("blocked", s.blocked)].into_iter().find(|(_, n)| *n == 1).map(|(k, _)| k);
            assert_eq!(got, Some(wanted), "{result}");
        }
    }
}

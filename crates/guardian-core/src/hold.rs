//! Downloads that are kept open for a while, so that a person can allow one before it is refused. This only says whether
//! and until when to wait. Nothing comes through here: afterwards the download is checked like any other.

use crate::Reason;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

/// Setting: minutes to wait for a person. Without it, or with 0, nothing is held.
pub const MINUTES: &str = "hold_minutes";
pub const LONGEST: i64 = 15;
/// The app says again and again that it can tell the person. After this many seconds without, nobody is listening.
const HEARD: i64 = 60;
/// After its time ran out, a version is refused at once for this long, so that a tool which tries again comes to an end.
const AGAIN: i64 = 5 * 60;
/// Requests that wait at once. More are refused at once.
const MOST: usize = 50;

/// Only what a person can allow without a closer look. A new signing key or a known problem deserve one without a
/// countdown, and malware can't be allowed at all.
pub fn holds(reason: &Reason) -> bool {
    matches!(reason, Reason::TooNew { .. } | Reason::UnknownDate | Reason::Unsigned)
}

#[derive(Default)]
struct Inner {
    listens_until: i64,
    requests: usize,
    until: HashMap<[String; 3], i64>,
}

#[derive(Default)]
pub struct Holds(Mutex<Inner>);

/// One request that waits. Dropping it, also when the tool hangs up, makes room for another.
pub struct Hold {
    holds: Arc<Holds>,
    pub until: i64,
    /// The first request of this hold, which tells the person.
    pub first: bool,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.holds.lock().requests -= 1;
    }
}

fn key(eco: &str, package: &str, version: &str) -> [String; 3] {
    [eco.into(), package.into(), version.into()]
}

impl Holds {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the person can be told right now, as the app says.
    pub fn listening(&self, on: bool, now: i64) {
        self.lock().listens_until = if on { now + HEARD } else { 0 };
    }

    /// Nothing if this request is not to wait. All requests for one version share the time of the first one.
    pub fn begin(self: &Arc<Self>, eco: &str, package: &str, version: &str, minutes: i64, now: i64) -> Option<Hold> {
        let mut inner = self.lock();
        if minutes <= 0 || now >= inner.listens_until || inner.requests >= MOST {
            return None;
        }
        inner.until.retain(|_, until| now < *until + AGAIN);
        let key = key(eco, package, version);
        let (until, first) = match inner.until.get(&key) {
            Some(&until) if now < until => (until, false),
            Some(_) => return None,
            None => {
                let until = now + minutes.min(LONGEST) * 60;
                inner.until.insert(key, until);
                (until, true)
            }
        };
        inner.requests += 1;
        Some(Hold { holds: self.clone(), until, first })
    }

    /// Until when a version is held, if it is.
    pub fn until(&self, eco: &str, package: &str, version: &str, now: i64) -> Option<i64> {
        self.lock().until.get(&key(eco, package, version)).copied().filter(|until| now < *until)
    }

    /// A person allowed it, so it can be held again should it ever be refused again.
    pub fn end(&self, eco: &str, package: &str, version: &str) {
        self.lock().until.remove(&key(eco, package, version));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_person_can_allow_at_a_glance_is_held() {
        assert!(holds(&Reason::UnknownDate) && holds(&Reason::Unsigned) && holds(&Reason::TooNew { published: 0, allowed_at: 1 }));
        for reason in [
            Reason::Malware { advisory: String::new() },
            Reason::Vulnerable { advisory: String::new() },
            Reason::OtherSigner { key: String::new() },
            Reason::BadSignature,
            Reason::Insecure,
            Reason::Denied,
        ] {
            assert!(!holds(&reason), "{reason:?}");
        }
    }

    #[test]
    fn nothing_is_held_unless_a_person_can_be_told() {
        let holds = Arc::new(Holds::default());
        assert!(holds.begin("npm", "a", "1", 1, 100).is_none(), "nobody listens yet");
        holds.listening(true, 100);
        assert!(holds.begin("npm", "a", "1", 0, 100).is_none(), "switched off");
        assert!(holds.begin("npm", "a", "1", 1, 100 + HEARD).is_none(), "the app went silent");
        holds.listening(false, 100);
        assert!(holds.begin("npm", "a", "1", 1, 100).is_none(), "it can't show anything");
    }

    #[test]
    fn requests_for_one_version_share_its_time_and_it_ends() {
        let holds = Arc::new(Holds::default());
        holds.listening(true, 100);
        let first = holds.begin("npm", "a", "1", 1, 100).unwrap();
        assert_eq!((first.until, first.first), (160, true));
        let next = holds.begin("npm", "a", "1", 1, 130).unwrap();
        assert_eq!((next.until, next.first), (160, false));
        assert_eq!(holds.until("npm", "a", "1", 159), Some(160));
        assert_eq!(holds.until("npm", "a", "1", 160), None);
        holds.listening(true, 170);
        assert!(holds.begin("npm", "a", "1", 1, 170).is_none(), "refused at once after its time");
        holds.listening(true, 160 + AGAIN);
        assert!(holds.begin("npm", "a", "1", 1, 160 + AGAIN).is_some(), "later it may wait again");
        holds.end("npm", "a", "1");
        assert_eq!(holds.until("npm", "a", "1", 160 + AGAIN), None);
    }

    #[test]
    fn only_so_many_requests_wait_at_once() {
        let holds = Arc::new(Holds::default());
        holds.listening(true, 100);
        let mut all: Vec<Hold> = (0..MOST).map(|i| holds.begin("npm", "a", &i.to_string(), 15, 100).unwrap()).collect();
        assert!(holds.begin("npm", "b", "1", 1, 100).is_none());
        all.pop();
        assert!(holds.begin("npm", "b", "1", 1, 100).is_some(), "one gave up, which made room");
    }
}

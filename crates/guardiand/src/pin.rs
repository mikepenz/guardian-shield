//! A PIN of our own, for Macs without Touch ID. The password of the Mac is often known to others, or to an agent.
//! Only the service knows what fits and counts wrong attempts, so starting the app again does not help to guess.

use aws_lc_rs::{pbkdf2, rand};
use guardian_core::Store;
use guardian_proxy::Error;
use std::{num::NonZeroU32, sync::Mutex};

/// State, and a rule: rounds, salt and what comes out, or empty without a PIN.
const PIN: &str = "pin";
/// State: how many attempts were wrong in a row, and when the last one was.
const WRONG: &str = "pin_wrong";
const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
/// This many are free. Then each one costs a longer wait, in minutes.
const FREE: usize = 5;
const WAITS: [i64; 4] = [1, 5, 15, 60];

/// Two attempts at once must not count as one.
static ONE: Mutex<()> = Mutex::new(());

pub fn is_set(store: &Store) -> Result<bool, Error> {
    Ok(store.state(PIN)?.is_some_and(|p| !p.is_empty()))
}

/// Replaces the PIN, or removes it.
pub fn set(store: &Store, pin: Option<&str>, detail: &str) -> Result<(), Error> {
    let kept = match pin {
        None => String::new(),
        Some(pin) if pin.chars().count() < 6 || pin.len() > 128 => return Err("the PIN needs 6 characters or more".into()),
        Some(pin) if pin.chars().all(|c| pin.starts_with(c)) => return Err("the PIN is the same character over and over".into()),
        Some(pin) => {
            let mut salt = [0; 16];
            rand::fill(&mut salt).map_err(|_| "no random numbers")?;
            let mut out = [0; 32];
            pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, &salt, pin.as_bytes(), &mut out);
            format!("{ROUNDS} {} {}", hex(&salt), hex(&out))
        }
    };
    store.set_rule(PIN, &kept, "confirm-with", detail)?;
    store.set_state(WRONG, "")?;
    Ok(())
}

/// The error is `pin-wrong` with how many are left before a wait, or `pin-wait` with the seconds until the next one counts.
pub fn check(store: &Store, pin: &str, now: i64) -> Result<(), Error> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let kept = store.state(PIN)?.unwrap_or_default();
    let mut parts = kept.split(' ');
    let (Some(rounds), Some(salt), Some(wanted)) =
        (parts.next().and_then(|r| r.parse().ok()), parts.next().and_then(bytes), parts.next().and_then(bytes))
    else {
        return Err("no-pin".into());
    };
    let wrong = store.state(WRONG)?.unwrap_or_default();
    let (count, last) = wrong.split_once(' ').and_then(|(c, l)| Some((c.parse::<usize>().ok()?, l.parse::<i64>().ok()?))).unwrap_or((0, 0));
    let wait = count.checked_sub(FREE).map_or(0, |over| WAITS[over.min(WAITS.len() - 1)] * 60);
    // A clock that was set back must not end the wait, nor make it last for years.
    let left = (last + wait - now).min(wait);
    if left > 0 {
        return Err(format!("pin-wait {left}").into());
    }
    // Counted first, so that stopping the service at the right moment does not give another try.
    store.set_state(WRONG, &format!("{} {now}", count + 1))?;
    if pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, pin.as_bytes(), &wanted).is_ok() {
        store.set_state(WRONG, "")?;
        return Ok(());
    }
    if count + 1 >= FREE {
        store.audit("wrong-pin", &format!("{} times in a row", count + 1))?;
    }
    Err(format!("pin-wrong {}", FREE.saturating_sub(count + 1)).into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn bytes(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_can_not_be_guessed_by_trying() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let say = |pin: &str, now: i64| check(&s, pin, now).map_err(|e| e.to_string());
        assert_eq!(say("123456", 0), Err("no-pin".into()));
        assert!(set(&s, Some("12345"), "").is_err() && set(&s, Some("0000000"), "").is_err() && !is_set(&s).unwrap());
        set(&s, Some("482913"), "").unwrap();
        assert!(is_set(&s).unwrap() && !s.state(PIN).unwrap().unwrap().contains("482913"));
        assert_eq!(say("482913", 100), Ok(()));
        for left in (0..5).rev() {
            assert_eq!(say("000001", 100), Err(format!("pin-wrong {left}")));
        }
        assert_eq!(say("482913", 101), Err("pin-wait 59".into()), "also the right one has to wait");
        assert_eq!(say("482913", -9_999), Err("pin-wait 60".into()), "the clock was set back");
        assert_eq!(say("000001", 160), Err("pin-wrong 0".into()));
        assert_eq!(say("482913", 220), Err("pin-wait 240".into()), "longer each time");
        assert_eq!(say("482913", 460), Ok(()));
        assert_eq!(say("000001", 461), Err("pin-wrong 4".into()), "counts from the start again");
        set(&s, None, "").unwrap();
        assert_eq!(say("482913", 500), Err("no-pin".into()));
    }
}

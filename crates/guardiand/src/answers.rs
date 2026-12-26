//! Answers that may be a few seconds old. The figures of the statistics move on with every download, and nobody can tell
//! one second apart. Asked again within that time, or by several windows at once, they are worked out once.
//!
//! Nothing that a person decides on belongs here: what waits, what is blocked and what is allowed is always asked afresh.

use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

type Slot = Arc<Mutex<Option<(Instant, Value)>>>;
static KEPT: LazyLock<Mutex<HashMap<(PathBuf, i64), Slot>>> = LazyLock::new(Mutex::default);

/// How many different questions are kept. A window asks for three periods.
const MOST: usize = 16;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The answer to `key` of the database at `store`, if one was made less than `ttl` ago. Else `make` is run, by one
/// asker at a time, and what it gave is kept. A failure is never kept.
pub fn kept<E>(store: &Path, key: i64, ttl: Duration, make: impl FnOnce() -> Result<Value, E>) -> Result<Value, E> {
    let slot = {
        let mut all = lock(&KEPT);
        if all.len() >= MOST && !all.contains_key(&(store.to_owned(), key)) {
            all.clear();
        }
        all.entry((store.to_owned(), key)).or_default().clone()
    };
    // Whoever comes second waits for the first, and then finds the answer.
    let mut held = lock(&slot);
    if let Some((at, answer)) = &*held
        && at.elapsed() < ttl
    {
        return Ok(answer.clone());
    }
    let answer = make()?;
    *held = Some((Instant::now(), answer.clone()));
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_answer_is_made_once_while_it_is_young_and_failures_are_not_kept() {
        let (path, made) = (PathBuf::from("/answers/test-one"), AtomicUsize::new(0));
        let ask = |ttl| kept(&path, 7, ttl, || Ok::<_, ()>(json!(made.fetch_add(1, Ordering::SeqCst))));
        assert_eq!(ask(Duration::from_secs(60)), Ok(json!(0)));
        assert_eq!(ask(Duration::from_secs(60)), Ok(json!(0)), "kept");
        assert_eq!(ask(Duration::ZERO), Ok(json!(1)), "too old for this asker");
        // Another database, or another question, is not answered from this one.
        assert_eq!(kept(Path::new("/answers/test-two"), 7, Duration::from_secs(60), || Ok::<_, ()>(json!("other"))), Ok(json!("other")));
        assert_eq!(kept(&path, 8, Duration::from_secs(60), || Ok::<_, ()>(json!("other period"))), Ok(json!("other period")));
        let failing = PathBuf::from("/answers/test-three");
        assert_eq!(kept(&failing, 1, Duration::from_secs(60), || Err::<Value, _>("no")), Err("no"));
        assert_eq!(kept(&failing, 1, Duration::from_secs(60), || Ok::<_, &str>(json!("fine"))), Ok(json!("fine")));
    }

    #[test]
    fn many_askers_at_once_make_it_once() {
        let (path, made) = (PathBuf::from("/answers/test-many"), Arc::new(AtomicUsize::new(0)));
        let asks: Vec<_> = (0..8)
            .map(|_| {
                let (path, made) = (path.clone(), made.clone());
                std::thread::spawn(move || {
                    kept(&path, 1, Duration::from_secs(60), || {
                        std::thread::sleep(Duration::from_millis(50));
                        Ok::<_, ()>(json!(made.fetch_add(1, Ordering::SeqCst)))
                    })
                })
            })
            .collect();
        for a in asks {
            assert_eq!(a.join().unwrap(), Ok(json!(0)));
        }
        assert_eq!(made.load(Ordering::SeqCst), 1);
    }
}

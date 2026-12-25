//! Diagnostics for finding problems: one file with times and levels that cannot grow without limit.
//!
//! What people decided is not here but in the audit history of the database, which is never shortened.
//! Never log headers, tokens or addresses with a query: they can hold secrets.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
    sync::atomic::{AtomicBool, Ordering},
};
use tracing::{Level, Metadata, level_filters::LevelFilter, subscriber::Interest};
pub use tracing::{debug, error, info, warn};
use tracing_subscriber::layer::{Context, Filter, Layer, SubscriberExt};

const LIMIT: u64 = 5 << 20;
/// Older files, with the endings 1 to 3.
const KEEP: u32 = 3;
static DETAILED: AtomicBool = AtomicBool::new(false);

/// Also writes every single download and why it was allowed.
pub fn detailed(on: bool) {
    if DETAILED.swap(on, Ordering::Relaxed) != on {
        tracing::callsite::rebuild_interest_cache();
    }
}

struct Ours;
impl<S> Filter<S> for Ours {
    fn enabled(&self, m: &Metadata<'_>, _: &Context<'_, S>) -> bool {
        // Libraries can log addresses in full, so only their warnings get in.
        let ours = m.target().starts_with("guardian");
        *m.level()
            <= if !ours {
                Level::WARN
            } else if DETAILED.load(Ordering::Relaxed) {
                Level::DEBUG
            } else {
                Level::INFO
            }
    }
    fn callsite_enabled(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::sometimes()
    }
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::DEBUG)
    }
}

/// Starts writing to `path`, readable only by its owner. Call it once, first thing.
pub fn start(path: &Path) -> io::Result<()> {
    let file = Mutex::new(Rotating::open(path, LIMIT)?);
    let layer = tracing_subscriber::fmt::layer().with_ansi(false).with_writer(file).with_filter(Ours);
    let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer));
    std::panic::set_hook(Box::new(|p| {
        let place = p.location().map(ToString::to_string).unwrap_or_default();
        let why = p
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        error!(target: "guardian", place, "crashed: {why}");
        eprintln!("crashed at {place}: {why}");
    }));
    Ok(())
}

/// The last lines, at most 1 MB.
pub fn tail(path: &Path, lines: usize) -> io::Result<String> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    f.seek(SeekFrom::Start(size.saturating_sub(1 << 20)))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    Ok(all[all.len().saturating_sub(lines)..].join("\n"))
}

struct Rotating {
    path: PathBuf,
    file: File,
    size: u64,
    limit: u64,
}

impl Rotating {
    fn open(path: &Path, limit: u64) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
        Ok(Self { path: path.to_owned(), size: file.metadata()?.len(), file, limit })
    }
    fn older(&self, n: u32) -> PathBuf {
        self.path.with_extension(format!("log.{n}"))
    }
}

impl Write for Rotating {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if self.size > self.limit {
            for n in (1..KEEP).rev() {
                let _ = fs::rename(self.older(n), self.older(n + 1));
            }
            fs::rename(&self.path, self.older(1))?;
            *self = Self::open(&self.path, self.limit)?;
        }
        self.file.write_all(line)?;
        self.size += line.len() as u64;
        Ok(line.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_make_room() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.log");
        let mut r = Rotating::open(&path, 100).unwrap();
        for i in 0..200 {
            writeln!(r, "line {i} with some text").unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1 + KEEP as usize);
        assert!(fs::read_dir(dir.path()).unwrap().all(|f| f.unwrap().metadata().unwrap().len() < 200));
        assert!(tail(&path, 1).unwrap().contains("line 199"));
    }

    #[test]
    fn details_can_be_switched_on_while_running() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.log");
        start(&path).unwrap();
        debug!(target: "guardian", "hidden");
        info!(target: "guardian", "shown");
        info!(target: "library", "foreign");
        detailed(true);
        debug!(target: "guardian", "detail");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("shown") && text.contains("detail") && !text.contains("hidden") && !text.contains("foreign"), "{text}");
    }
}

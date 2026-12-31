//! SQLite databases. Every text of the tables that hold conversations is looked at, whatever their columns are called,
//! so a change of an agent's schema hides nothing. Some keep texts compressed, which is undone and redone.
//!
//! Only the named tables are read: others may hold the login of the agent itself.

use super::{About, Find, Format, Piece, Stamp, masks};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, types::ValueRef};
use std::{
    fs, io,
    io::Read as _,
    path::{Path, PathBuf},
    time::Duration,
};

/// What one compressed text may unpack to.
const MOST: u64 = 256 << 20;
const PACKED: &[u8] = &[0x28, 0xB5, 0x2F, 0xFD];
const WAIT: Duration = Duration::from_secs(2);

pub struct Database(pub &'static [&'static str]);

/// Fixed words, so that no error can repeat what a database says.
fn told(error: rusqlite::Error) -> io::Error {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    io::Error::other(match error.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => "The database is in use. Quit the agent and try again.",
        _ => "Not a database that can be read.",
    })
}

/// A name as SQL takes it.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The text of a value, unpacked if it is compressed, and whether it was.
fn text(value: ValueRef<'_>) -> Option<(std::borrow::Cow<'_, [u8]>, bool)> {
    let bytes = match value {
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes,
        _ => return None,
    };
    if !bytes.starts_with(PACKED) {
        return Some((bytes.into(), false));
    }
    let mut out = Vec::new();
    zstd::Decoder::new(bytes).ok()?.take(MOST).read_to_end(&mut out).ok()?;
    ((out.len() as u64) < MOST).then(|| (out.into(), true))
}

/// What the other columns of a row say about its texts.
fn about(table: &str, names: &[String], row: &rusqlite::Row) -> About {
    let column = |wanted: &[&str]| {
        wanted.iter().find_map(|w| {
            let at = names.iter().position(|n| n == w)?;
            match row.get_ref(at).ok()? {
                ValueRef::Text(t) if t.len() < 1024 => std::str::from_utf8(t).ok().map(str::to_owned),
                _ => None,
            }
        })
    };
    let own = matches!(table, "session" | "session_v2" | "threads").then(|| column(&["id"])).flatten();
    // Keys such as `bubbleId:<conversation>:<message>`.
    let by_key = || column(&["key"]).and_then(|k| k.split(':').nth(1).map(str::to_owned));
    const TIMES: [&str; 4] = ["created_at", "updated_at", "time_created", "timestamp"];
    let written = column(&TIMES).filter(|d| d.len() >= 10 && d.as_bytes()[4] == b'-').and_then(|d| d.get(..10).map(str::to_owned));
    // Or counted since 1970, in seconds or in milliseconds.
    let counted = || {
        TIMES.iter().find_map(|w| match row.get_ref(names.iter().position(|n| n == w)?).ok()? {
            ValueRef::Integer(t) if t > 1_000_000_000 => Some(date(if t > 100_000_000_000 { t / 1000 } else { t })),
            _ => None,
        })
    };
    About {
        conversation: column(&["session_id", "sessionID", "thread_id"]).or(own).or_else(by_key),
        folder: column(&["directory", "folder_paths", "cwd"]),
        day: written.or_else(counted),
    }
}

/// `2026-01-31`, from seconds since 1970.
fn date(seconds: i64) -> String {
    // Howard Hinnant's `civil_from_days`.
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    format!("{:04}-{month:02}-{day:02}", year + era * 400 + i64::from(month <= 2))
}

impl Database {
    /// The named tables that the database has.
    fn tables(&self, db: &Connection) -> rusqlite::Result<Vec<&'static str>> {
        let mut has = db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?;
        self.0.iter().filter_map(|&t| has.exists([t]).map(|yes| yes.then_some(t)).transpose()).collect()
    }

    fn each_piece(&self, path: &Path, each: &mut dyn FnMut(Piece)) -> rusqlite::Result<()> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        db.busy_timeout(WAIT)?;
        for table in self.tables(&db)? {
            let mut select = db.prepare(&format!("SELECT * FROM {}", quoted(table)))?;
            let names: Vec<String> = select.column_names().map(str::to_owned).collect();
            let mut rows = select.query([])?;
            while let Some(row) = rows.next()? {
                let about = about(table, &names, row);
                for at in 0..names.len() {
                    if let Some((bytes, _)) = text(row.get_ref(at)?) {
                        each(Piece { bytes: &bytes, line: None, about: about.clone() });
                    }
                }
            }
        }
        Ok(())
    }

    fn change(&self, path: &Path, find: &mut Find) -> rusqlite::Result<(usize, bool)> {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        db.busy_timeout(WAIT)?;
        // What is replaced is written over with zeros, or it would stay in the free pages of the file.
        db.query_row("PRAGMA secure_delete = ON", [], |_| Ok(()))?;
        let tables = self.tables(&db)?;
        let all = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut places = 0;
        for table in tables {
            let mut changes = Vec::new();
            {
                let mut select = all.prepare(&format!("SELECT rowid, * FROM {}", quoted(table)))?;
                let names: Vec<String> = select.column_names().map(str::to_owned).collect();
                let mut rows = select.query([])?;
                while let Some(row) = rows.next()? {
                    let id: i64 = row.get(0)?;
                    for (at, name) in names.iter().enumerate().skip(1) {
                        let value = row.get_ref(at)?;
                        let Some((bytes, packed)) = text(value) else { continue };
                        let spans = masks(&bytes, find(&bytes));
                        if spans.is_empty() {
                            continue;
                        }
                        places += spans.len();
                        let mut new = bytes.into_owned();
                        spans.into_iter().for_each(|s| new[s].fill(b'*'));
                        if packed {
                            new = zstd::encode_all(new.as_slice(), 0).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
                        }
                        // Text stays text.
                        changes.push((id, name.clone(), matches!(value, ValueRef::Text(_)) && !packed, new));
                    }
                }
            }
            for (id, column, is_text, new) in changes {
                let value = if is_text { ValueRef::Text(&new) } else { ValueRef::Blob(&new) };
                // A table may say to drop rows that become alike. This must never happen.
                let update = format!("UPDATE OR ABORT {} SET {} = ?1 WHERE rowid = ?2", quoted(table), quoted(&column));
                all.execute(&update, rusqlite::params![value, id])?;
            }
        }
        all.commit()?;
        // The old pages are in the log until it is written into the file and cut off.
        let busy: i64 = match places {
            0 => 0,
            _ => db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?,
        };
        Ok((places, busy != 0))
    }
}

impl Format for Database {
    fn read(&self, path: &Path, each: &mut dyn FnMut(Piece)) -> io::Result<()> {
        self.each_piece(path, each).map_err(told)
    }

    fn overwrite(&self, path: &Path, find: &mut Find) -> io::Result<usize> {
        match self.change(path, find).map_err(told)? {
            (_, true) => Err(io::Error::other("The log of the database still holds it. Quit the agent and remove it again.")),
            (places, false) => Ok(places),
        }
    }

    /// With the log beside the file, where new conversations are first.
    fn stamp(&self, path: &Path, meta: &fs::Metadata) -> Stamp {
        let mut log = path.as_os_str().to_owned();
        log.push("-wal");
        let log = fs::metadata(PathBuf::from(log)).ok();
        Stamp {
            len: meta.len() + log.as_ref().map_or(0, fs::Metadata::len),
            modified: meta.modified().ok().max(log.and_then(|l| l.modified().ok())),
        }
    }
}

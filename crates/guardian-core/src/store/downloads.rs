//! Downloads that did not pass through us, compared afterwards with the list of checksums that their source publishes.
//! It finds what differs, but cannot keep anyone from using it.

use super::{Store, lock, writing};
use guardian_registry::Ecosystem;
use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS listed(eco TEXT, package TEXT, version TEXT, sha256 TEXT, PRIMARY KEY(eco, package, version)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS downloaded(eco TEXT, package TEXT, version TEXT, sha256 TEXT, matches INTEGER, present INTEGER, at INTEGER, PRIMARY KEY(eco, package, version)) WITHOUT ROWID;";

/// The list unpacked, which is about a tenth of this.
const MOST: u64 = 256 << 20;

/// A download as it was found on the Mac.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Download {
    pub package: String,
    pub version: String,
    pub sha256: String,
    /// When the file was last changed.
    pub at: i64,
}

/// What is known about a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compared {
    Matches,
    /// The file is still there and is not what the list names.
    Differs,
    /// The list names no checksum for this version.
    NoChecksum,
    /// There was no file to compare, or the list names another version by now.
    Unchecked,
}

/// Says which files differ now that the list or the files changed. A file that matched once stays fine: makers sometimes
/// replace the file of a version, and the list then names only the new one.
const COMPARE: &str = "UPDATE downloaded SET matches = instr(l.sha256, downloaded.sha256) > 0,
    at = CASE WHEN matches IS (instr(l.sha256, downloaded.sha256) > 0) THEN at ELSE ?2 END
    FROM listed l WHERE downloaded.eco = ?1 AND l.eco = ?1 AND l.package = downloaded.package AND l.version = downloaded.version AND l.sha256 != '' AND downloaded.matches IS NOT 1";

impl Store {
    /// `files` is every download of an ecosystem that is on the Mac now. Each also counts as used, in no known project.
    pub fn found_downloads(&self, eco: &dyn Ecosystem, files: &[Download], now: i64) -> Result<()> {
        let c = lock(&self.write);
        let tx = writing(&c)?;
        tx.execute("UPDATE downloaded SET present=0 WHERE eco=?", [eco.id()])?;
        for f in files {
            tx.prepare_cached(
                "INSERT INTO downloaded(eco,package,version,sha256,present,at) VALUES(?1,?2,?3,?4,1,?5) ON CONFLICT DO UPDATE SET present=1,
                 matches = CASE WHEN sha256 = ?4 THEN matches END, at = CASE WHEN sha256 = ?4 THEN at ELSE ?5 END, sha256 = ?4",
            )?
            .execute(params![eco.id(), f.package, f.version, f.sha256, now])?;
            tx.prepare_cached("INSERT INTO used(eco,package,version,project,first,last,count) VALUES(?1,?2,?3,'',?4,?4,0) ON CONFLICT DO UPDATE SET last=MAX(last,?4), gone=0")?
                .execute(params![eco.id(), f.package, f.version, f.at.min(now)])?;
        }
        tx.execute(COMPARE, params![eco.id(), now])?;
        tx.commit()?;
        drop(c);
        self.tell();
        Ok(())
    }

    /// Replaces the list of checksums of an ecosystem with the one in this file, which may be packed.
    pub fn import_listed(&self, eco: &dyn Ecosystem, path: &Path, now: i64) -> std::io::Result<usize> {
        let mut file = File::open(path)?;
        let mut start = [0u8; 2];
        let packed = file.read(&mut start)? == 2 && start == [0x1f, 0x8b];
        let file = File::open(path)?;
        let mut body = Vec::new();
        let text: Box<dyn Read> = if packed { Box::new(flate2::read::GzDecoder::new(file)) } else { Box::new(file) };
        text.take(MOST).read_to_end(&mut body)?;
        let all = eco.listed(&body);
        // An empty answer must not take away what was known.
        if all.is_empty() {
            return Err(std::io::Error::other("the list names nothing"));
        }
        let c = lock(&self.write);
        let run = || -> Result<()> {
            let tx = writing(&c)?;
            tx.execute("DELETE FROM listed WHERE eco=?", [eco.id()])?;
            let mut insert = tx.prepare("INSERT OR REPLACE INTO listed VALUES(?,?,?,?)")?;
            for l in &all {
                insert.execute(params![eco.id(), l.package, l.version, l.sha256.join(",")])?;
            }
            drop(insert);
            tx.execute(COMPARE, params![eco.id(), now])?;
            tx.commit()
        };
        run().map_err(std::io::Error::other)?;
        drop(c);
        self.tell();
        Ok(all.len())
    }

    /// The list was replaced by another process, so what shows it has to look again.
    pub fn listed_changed(&self) {
        self.tell();
    }

    /// Whether anything on this Mac came past us, so the list is worth having.
    pub fn has_outside(&self, eco: &dyn Ecosystem) -> Result<bool> {
        let used = self.query("SELECT DISTINCT package FROM used WHERE eco=?", [eco.id()], |r| r.get::<_, String>(0))?;
        Ok(used.iter().any(|p| eco.is_outside(p)))
    }

    pub fn compared(&self, eco: &dyn Ecosystem, package: &str, version: &str) -> Result<Compared> {
        let of = [eco.id(), package, version];
        let c = lock(&self.read);
        let found: Option<(Option<bool>, bool)> = c
            .prepare_cached("SELECT matches, present FROM downloaded WHERE eco=? AND package=? AND version=?")?
            .query_row(of, |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(match found {
            Some((Some(true), _)) => Compared::Matches,
            Some((Some(false), true)) => Compared::Differs,
            _ => {
                let listed: Option<String> = c
                    .prepare_cached("SELECT sha256 FROM listed WHERE eco=? AND package=? AND version=?")?
                    .query_row(of, |r| r.get(0))
                    .optional()?;
                if listed.is_some_and(|s| s.is_empty()) { Compared::NoChecksum } else { Compared::Unchecked }
            }
        })
    }

    /// Files that are there and differ, found so since this moment: ecosystem, package and version.
    pub fn differing(&self, since: i64) -> Result<Vec<(String, String, String)>> {
        self.query(
            "SELECT eco, package, version FROM downloaded WHERE present=1 AND matches=0 AND at > ? ORDER BY at DESC, package",
            [since],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_registry::by_id;

    #[test]
    fn compares_what_was_found_with_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("a.db")).unwrap();
        let eco = by_id("homebrew").unwrap();
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let found = |package: &str, version: &str, sha256: &str| Download {
            package: package.into(),
            version: version.into(),
            sha256: sha256.into(),
            at: 1,
        };
        let list = dir.path().join("list");
        let write = |app: &str, version: &str| {
            let body = format!(
                r#"[{{"token":"{app}","version":"{version}","sha256":"{a}"}},{{"token":"free","version":"latest","sha256":"no_check"}}]"#
            );
            std::fs::write(&list, body).unwrap();
        };
        let compared = |package: &str| store.compared(eco, package, "1").unwrap();
        assert!(!store.has_outside(eco).unwrap());
        store.found_downloads(eco, &[found("cask/good", "1", &a), found("cask/bad", "1", &b)], 10).unwrap();
        assert_eq!((compared("cask/good"), store.differing(0).unwrap().len()), (Compared::Unchecked, 0));

        write("good", "1");
        assert_eq!(store.import_listed(eco, &list, 20).unwrap(), 2);
        assert_eq!((compared("cask/good"), compared("cask/bad")), (Compared::Matches, Compared::Unchecked));
        write("bad", "1");
        store.import_listed(eco, &list, 30).unwrap();
        assert_eq!((compared("cask/good"), compared("cask/bad")), (Compared::Matches, Compared::Differs), "what was decided stays");
        assert_eq!(store.differing(29).unwrap(), [("homebrew".into(), "cask/bad".into(), "1".into())]);
        assert_eq!(store.compared(eco, "cask/free", "latest").unwrap(), Compared::NoChecksum);

        // Found again, it is no news. Gone, it is no warning either.
        store.found_downloads(eco, &[found("cask/bad", "1", &b)], 40).unwrap();
        assert_eq!(store.differing(30).unwrap().len(), 0);
        store.found_downloads(eco, &[], 50).unwrap();
        assert_eq!((compared("cask/bad"), store.differing(0).unwrap().len()), (Compared::Unchecked, 0));
        store.found_downloads(eco, &[found("cask/bad", "1", &a)], 60).unwrap();
        assert_eq!(compared("cask/bad"), Compared::Matches);

        // The maker replaced the file, and we still have the one that was right.
        std::fs::write(&list, format!(r#"[{{"token":"bad","version":"1","sha256":"{}"}}]"#, "c".repeat(64))).unwrap();
        store.import_listed(eco, &list, 65).unwrap();
        assert_eq!((compared("cask/bad"), store.differing(0).unwrap().len()), (Compared::Matches, 0));
        // But a file that changes is compared anew.
        store.found_downloads(eco, &[found("cask/bad", "1", &b)], 66).unwrap();
        assert_eq!(compared("cask/bad"), Compared::Differs);
        store.found_downloads(eco, &[found("cask/bad", "1", &"c".repeat(64))], 67).unwrap();

        assert!(store.has_outside(eco).unwrap(), "what was found counts as used");
        std::fs::write(&list, "{}").unwrap();
        assert!(store.import_listed(eco, &list, 70).is_err());
        assert_eq!(compared("cask/bad"), Compared::Matches);
    }
}

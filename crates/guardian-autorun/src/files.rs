//! Reading, with limits. What is not a file is not opened for long, and a link that leaves the repository is not
//! followed, so that a folder cannot have files of the person read for it.

use std::{
    fmt, fs,
    io::{self, Read as _},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
};

/// A file of settings.
pub const SETTINGS: u64 = 1 << 20;
/// A script that a setting runs.
pub const SCRIPT: u64 = 4 << 20;

/// The folder of a project, and how far its links may lead.
#[derive(Debug, Clone)]
pub struct Project {
    pub folder: PathBuf,
    /// The repository it is in, or the folder itself.
    pub within: PathBuf,
}

#[derive(Debug)]
pub enum Refused {
    /// It leads to a file outside of the project.
    Outside,
    /// Larger than the limit. Holds what could still be looked at, and whether that was all of it.
    Large {
        bytes: Vec<u8>,
        all: bool,
    },
    Failed(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Outside => f.write_str("It is a link that leads out of the project."),
            Self::Large { .. } => f.write_str("It is too large to be read."),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

pub struct Loaded {
    /// At most as much as the limit.
    pub bytes: Vec<u8>,
    /// Of the whole file.
    pub size: u64,
}

/// The start of a file, up to `limit`. `None` if there is none.
pub fn load(path: &Path, limit: u64, within: &Path) -> Result<Option<Loaded>, Refused> {
    let failed = |e: io::Error| Refused::Failed(e.to_string());
    let missing = |e: &io::Error| matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory);
    let real = match fs::canonicalize(path) {
        Ok(real) => real,
        Err(e) if missing(&e) => return Ok(None),
        Err(e) => return Err(failed(e)),
    };
    if !real.starts_with(fs::canonicalize(within).map_err(failed)?) {
        return Err(Refused::Outside);
    }
    // Opening a pipe would wait forever without this flag.
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(&real).map_err(failed)?;
    let meta = file.metadata().map_err(failed)?;
    if !meta.is_file() {
        return Err(Refused::Failed("It is not a file.".into()));
    }
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).map_err(failed)?;
    Ok(Some(Loaded { bytes, size: meta.len() }))
}

/// Editors also read UTF-16, which has a mark at its start.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|pair| unit(*pair));
        char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        bytes => String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned(),
    }
}

/// The text of a file of settings.
pub fn settings(path: &Path, within: &Path) -> Result<Option<String>, Refused> {
    settings_up_to(path, within, SETTINGS)
}

/// The same, for a file that is known to grow larger.
pub fn settings_up_to(path: &Path, within: &Path, most: u64) -> Result<Option<String>, Refused> {
    // A file beyond the limit is still looked at for a few words, as far as a script would be read.
    let read = most.max(SCRIPT);
    let Some(Loaded { bytes, size }) = load(path, read, within)? else { return Ok(None) };
    if size > most {
        let all = size <= read;
        return Err(Refused::Large { bytes, all });
    }
    Ok(Some(decode(&bytes)))
}

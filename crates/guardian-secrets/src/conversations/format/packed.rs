//! Files of text that are compressed with Zstandard, as agents keep old conversations. They cannot be overwritten in
//! place, so a new file takes the place of the old one.

use super::{About, Find, Format, Piece, blocks, masks};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Write as _},
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    path::Path,
};

/// What one file may unpack to, so that a small one cannot take all the memory.
const MOST: u64 = 1 << 30;

pub struct Packed;

fn unpacked(path: &Path) -> io::Result<impl io::Read> {
    Ok(zstd::Decoder::new(File::open(path)?)?.take(MOST))
}

impl Format for Packed {
    fn read(&self, path: &Path, each: &mut dyn FnMut(Piece)) -> io::Result<()> {
        blocks(unpacked(path)?, |_, line, bytes| each(Piece { bytes, line: Some(line), about: About::default() }))
    }

    fn overwrite(&self, path: &Path, find: &mut Find) -> io::Result<usize> {
        let before = fs::metadata(path)?;
        let mut text = Vec::new();
        unpacked(path)?.read_to_end(&mut text)?;
        if text.len() as u64 >= MOST {
            return Err(io::Error::other("It is too large to be changed."));
        }
        let mut spans = Vec::new();
        blocks(text.as_slice(), |start, _, bytes| {
            let start = start as usize;
            spans.extend(masks(bytes, find(bytes)).into_iter().map(|s| start + s.start..start + s.end));
        })?;
        if spans.is_empty() {
            return Ok(0);
        }
        spans.iter().for_each(|s| text[s.clone()].fill(b'*'));

        let new = path.with_extension("zst.new");
        let mode = before.permissions().mode();
        let written = OpenOptions::new().write(true).create_new(true).mode(mode & 0o777).open(&new).and_then(|mut file| {
            file.write_all(&zstd::encode_all(text.as_slice(), 0)?)?;
            file.sync_all()?;
            let now = fs::metadata(path)?;
            if (now.len(), now.modified().ok()) != (before.len(), before.modified().ok()) {
                return Err(io::Error::other("It changed while the secret was removed. Try again."));
            }
            fs::rename(&new, path)
        });
        if written.is_err() {
            let _ = fs::remove_file(&new);
        }
        written.map(|()| spans.len())
    }
}

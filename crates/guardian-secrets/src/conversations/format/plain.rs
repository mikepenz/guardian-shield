//! Files of text, such as lines of JSON. They grow to hundreds of megabytes, so they are read a block of whole lines at
//! a time, and overwritten where they stand: an agent that is still writing only adds to the end.

use super::{About, Find, Format, Piece, masks};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::unix::fs::FileExt as _,
    path::Path,
};

pub const BLOCK: usize = 4 << 20;
/// A longer line is searched in pieces.
const MOST_LINE: usize = 64 << 20;

/// Gives `each` the text a block of whole lines at a time, with where it starts and the number of its first line.
pub fn blocks(mut from: impl Read, mut each: impl FnMut(u64, usize, &[u8])) -> io::Result<()> {
    let (mut held, mut start, mut line) = (Vec::new(), 0, 1);
    loop {
        let before = held.len();
        let read = (&mut from).take(BLOCK as u64).read_to_end(&mut held)?;
        // Up to the last line end, unless there is no more to come or one line fills all there is room for.
        let whole = match held[before..].iter().rposition(|&b| b == b'\n') {
            _ if read == 0 => held.len(),
            Some(end) => before + end + 1,
            None if held.len() >= MOST_LINE => held.len(),
            None => continue,
        };
        if whole > 0 {
            each(start, line, &held[..whole]);
            start += whole as u64;
            line += held[..whole].iter().filter(|&&b| b == b'\n').count();
            held.drain(..whole);
        }
        if read == 0 {
            return Ok(());
        }
    }
}

pub struct Plain;

impl Format for Plain {
    fn read(&self, path: &Path, each: &mut dyn FnMut(Piece)) -> io::Result<()> {
        blocks(File::open(path)?, |_, line, bytes| each(Piece { bytes, line: Some(line), about: About::default() }))
    }

    fn overwrite(&self, path: &Path, find: &mut Find) -> io::Result<usize> {
        let mut found: Vec<(u64, Vec<u8>)> = Vec::new();
        blocks(File::open(path)?, |start, _, bytes| {
            found.extend(masks(bytes, find(bytes)).into_iter().map(|s| (start + s.start as u64, bytes[s].to_vec())));
        })?;
        if found.is_empty() {
            return Ok(0);
        }
        let file: File = OpenOptions::new().read(true).write(true).open(path)?;
        for (at, was) in &found {
            // The file may have been written anew since it was read. Then nothing is written where the secret was.
            let mut is = vec![0; was.len()];
            file.read_exact_at(&mut is, *at)?;
            if is != *was {
                return Err(io::Error::other("It changed while the secret was removed. Try again."));
            }
            file.write_all_at(&vec![b'*'; was.len()], *at)?;
        }
        file.sync_all()?;
        Ok(found.len())
    }
}

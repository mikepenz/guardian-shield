//! Code that does not look like code: a script under the name of a font or a picture, or one that no person reads.

use super::Seen;
use crate::runs::{Content, Run};

/// Names of files that hold no code.
const DISGUISES: &[&str] =
    &["woff", "woff2", "ttf", "otf", "eot", "png", "jpg", "jpeg", "gif", "ico", "bmp", "webp", "svg", "pdf", "mp3", "mp4", "wav", "css"];
const LARGE: u64 = 2 << 20;
const LONG_LINE: usize = 20_000;

pub fn look(seen: &Seen) -> Option<&'static str> {
    // By the command, so that a file that is not there or not read is still told.
    let named = seen.commands.iter().flatten().filter_map(crate::shell::call).filter(|c| c.reads.is_some()).any(|c| {
        c.scripts.iter().any(|script| {
            let extension = std::path::Path::new(script).extension();
            extension.is_some_and(|e| DISGUISES.iter().any(|d| e.eq_ignore_ascii_case(d)))
        })
    });
    if named {
        return Some("Runs a file that is named like a font, a picture or a document.");
    }
    seen.runs.iter().filter(|r| r.interpreted).find_map(of)
}

fn of(run: &Run) -> Option<&'static str> {
    let Content::File { bytes, size } = &run.content else { return None };
    if bytes.contains(&0) {
        return Some("Hands a file that is no text to an interpreter.");
    }
    (*size > LARGE || bytes.split(|b| *b == b'\n').any(|line| line.len() > LONG_LINE))
        .then_some("Runs a script that is very large or has a huge line.")
}

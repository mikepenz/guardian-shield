//! A part of it is where a person who looks at the file or the command does not see it.

use super::Seen;
use crate::runs::Content;

/// Blanks after which the rest of a line of a settings file is off the screen.
const IN_A_FILE: usize = 150;
/// The same within a command.
const IN_A_COMMAND: usize = 40;

pub fn look(seen: &Seen) -> Option<&'static str> {
    let command = seen.entry.command.text();
    let code = seen.runs.iter().filter(|r| r.run).filter_map(|r| match &r.content {
        Content::File { bytes, .. } if !bytes.contains(&0) => Some(String::from_utf8_lossy(bytes)),
        Content::Script(text) => Some(text.as_str().into()),
        _ => None,
    });
    let turned = turns_text(&command) || turns_text(&seen.entry.written) || code.into_iter().any(|c| turns_text(&c));
    if turned {
        return Some("Has characters that are not seen or that turn text around.");
    }
    let padded = padded(&seen.entry.written, IN_A_FILE) || padded(&command, IN_A_COMMAND);
    padded.then_some("A long gap pushes a part of it off the screen.")
}

/// Marks that reorder text, and the tag characters that nothing shows. Flags are written with tags after a black flag.
fn turns_text(text: &str) -> bool {
    let mut flag = false;
    text.chars().any(|c| match c {
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => true,
        '\u{e0000}'..='\u{e007f}' => !flag,
        c => {
            flag = c == '\u{1f3f4}';
            false
        }
    })
}

/// Whether a line goes on after a run of blanks of at least this length. An indented line does not count.
fn padded(text: &str, most: usize) -> bool {
    text.split(['\n', '\r']).any(|line| {
        let (mut blanks, mut before) = (0, false);
        line.chars().any(|c| {
            if c.is_whitespace() {
                blanks += 1;
                return false;
            }
            // Indented by more than anyone does, or after something else.
            let hidden = blanks >= most && (before || blanks >= IN_A_FILE);
            (blanks, before) = (0, true);
            hidden
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_gaps_and_turned_text() {
        let gap = " ".repeat(60);
        assert!(padded(&format!("a{gap}b"), 40) && !padded(&format!("{gap}b"), 40) && !padded(&format!("a{gap}\nb"), 40));
        assert!(padded(&format!("{}b", " ".repeat(200)), 40) && !padded("a    b", 40));
        assert!(turns_text("a\u{202e}b") && turns_text("\u{e0041}"));
        assert!(!turns_text("\u{1f3f4}\u{e0067}\u{e0062}\u{e007f} é"));
    }
}

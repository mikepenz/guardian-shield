//! What of a folder's text may be shown: masked, short, and with nothing that changes a terminal or hides a part.

use std::fmt::Write as _;

const COMMAND: usize = 400;
const TITLE: usize = 120;
/// A longer run of blanks is told as a number.
const BLANKS: usize = 8;

/// Characters that are not seen, or that turn the text around them.
pub fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// With control characters and unseen ones written out, and long runs of blanks told by their number.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blanks = 0;
    let end = |out: &mut String, blanks: &mut usize| {
        if *blanks > BLANKS {
            let _ = write!(out, " [{blanks} blanks] ");
        } else {
            out.extend(std::iter::repeat_n(' ', *blanks));
        }
        *blanks = 0;
    };
    for c in text.chars() {
        // Blank characters of other scripts too, which a line can be padded with.
        if c == '\t' || (c.is_whitespace() && !c.is_control()) {
            blanks += 1;
            continue;
        }
        end(&mut out, &mut blanks);
        match c {
            '\n' => out.push_str("\\n "),
            c if c.is_control() || unseen(c) => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    end(&mut out, &mut blanks);
    out
}

fn short(text: String, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}… (shortened)", &text[..at]),
        None => text,
    }
}

pub fn command(text: &str) -> String {
    // Masked first, so that no part of a secret is left by shortening it.
    short(visible(guardian_secrets::mask(text).trim()), COMMAND)
}

pub fn title(text: &str) -> String {
    short(visible(&guardian_secrets::mask(text)), TITLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_what_would_be_hidden() {
        assert_eq!(visible("a\u{1b}[2J\rb\u{202e}c\nd"), "a\\u{1b}[2J\\u{d}b\\u{202e}c\\n d");
        assert_eq!(command(&format!("echo hi;{}curl x", " ".repeat(500))), "echo hi; [500 blanks] curl x");
        assert!(command(&"é".repeat(1000)).ends_with("é… (shortened)"));
    }
}

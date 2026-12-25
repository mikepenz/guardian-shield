//! A marked part of a settings file. Removing it leaves the file as it was, including edits made in the meantime.
//! Each feature has marks of its own, so several can stand in one file.

pub struct Block {
    pub start: &'static str,
    pub end: &'static str,
}

impl Block {
    /// `text` must not have this block yet.
    pub fn add(&self, text: &str, lines: &[String], top: bool) -> String {
        let block = self.with(lines);
        match text {
            _ if top => format!("{block}\n{text}"),
            "" => format!("{block}\n"),
            t if t.ends_with('\n') => format!("{t}{block}\n"),
            // Without a line break at the end as well, which tells `remove` to take back the one before the block.
            t => format!("{t}\n{block}"),
        }
    }

    /// Whether the block with exactly these lines stands in the text, wherever that is.
    pub fn holds(&self, text: &str, lines: &[String]) -> bool {
        text.contains(&self.with(lines))
    }

    fn with(&self, lines: &[String]) -> String {
        format!("{}\n{}\n{}", self.start, lines.join("\n"), self.end)
    }

    /// The text without the block. `None` when only a part of the block is left.
    pub fn remove(&self, text: &str) -> Option<String> {
        let Some(start) = text.find(self.start) else { return (!text.contains(self.end)).then(|| text.to_owned()) };
        let end = start + text[start..].find(self.end)? + self.end.len();
        let (before, after) = (&text[..start], &text[end..]);
        let own = match after.strip_prefix('\n') {
            Some(after) => format!("{before}{after}"),
            None => format!("{}{after}", before.strip_suffix('\n').unwrap_or(before)),
        };
        (!own.contains(self.start) && !own.contains(self.end)).then_some(own)
    }
}

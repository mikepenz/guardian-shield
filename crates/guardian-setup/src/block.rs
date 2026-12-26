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

    /// For lines that belong under a header, such as `[global]`: right after it if the text has it, and together with it
    /// at the end otherwise, since a header must not stand twice. `text` must not have this block yet.
    pub fn add_under(&self, text: &str, header: &str, lines: &[String]) -> String {
        let mut end = 0;
        let found = text.split_inclusive('\n').any(|line| {
            end += line.len();
            line.split(['#', ';']).next().is_some_and(|l| l.trim() == header)
        });
        if !found {
            return self.add(text, &with_header(header, lines), false);
        }
        let (head, rest) = text.split_at(end);
        let block = self.with(lines);
        match head.strip_suffix('\n') {
            Some(_) => format!("{head}{block}\n{rest}"),
            None => format!("{head}\n{block}"),
        }
    }

    /// [`Self::remove`] for [`Self::add_under`]: a header that came with our lines stays if the person has lines of their
    /// own under it by now, since those would be left without one.
    pub fn remove_under(&self, text: &str, header: &str) -> Option<String> {
        let own = self.remove(text)?;
        let Some(start) = text.find(self.start) else { return Some(own) };
        let block = &text[start..];
        let brought = block.lines().nth(1) == Some(header);
        let after = &block[block.find(self.end)? + self.end.len()..];
        let next = after.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with(['#', ';']));
        if brought && next.is_some_and(|l| !l.starts_with('[')) {
            return Some(format!("{}{header}{after}", &text[..start]));
        }
        Some(own)
    }

    /// Whether the block with exactly these lines stands in the text, wherever that is.
    pub fn holds(&self, text: &str, lines: &[String]) -> bool {
        text.contains(&self.with(lines))
    }

    /// The same for [`Self::add_under`].
    pub fn holds_under(&self, text: &str, header: &str, lines: &[String]) -> bool {
        self.holds(text, lines) || self.holds(text, &with_header(header, lines))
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

fn with_header(header: &str, lines: &[String]) -> Vec<String> {
    [header.to_owned()].into_iter().chain(lines.iter().cloned()).collect()
}

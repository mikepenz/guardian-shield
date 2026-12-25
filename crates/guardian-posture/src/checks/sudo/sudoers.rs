//! Reads the rules of `sudo` as far as the checks need them.

use crate::Mac;
use std::{fs, io, path::Path};

const MAIN: &str = "/etc/sudoers";
/// Words that can stand in front of a command, each followed by a colon.
const TAGS: [&str; 14] = [
    "EXEC",
    "NOEXEC",
    "FOLLOW",
    "NOFOLLOW",
    "LOG_INPUT",
    "NOLOG_INPUT",
    "LOG_OUTPUT",
    "NOLOG_OUTPUT",
    "MAIL",
    "NOMAIL",
    "INTERCEPT",
    "NOINTERCEPT",
    "SETENV",
    "NOSETENV",
];

#[derive(Default)]
pub struct Sudoers {
    /// Name and value of a setting, and whether it holds for everyone. In order, since the last one counts.
    settings: Vec<(String, String, bool)>,
    /// Commands that need no password.
    pub free: Vec<String>,
}

impl Sudoers {
    pub fn read(mac: &Mac) -> io::Result<Self> {
        let mut all = Self::default();
        all.file(mac, Path::new(MAIN), 0)?;
        Ok(all)
    }

    /// Every value that is in effect for someone: the last one for everyone, and those with limits.
    pub fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        let last = self.settings.iter().rposition(|(n, _, everyone)| n == name && *everyone);
        self.settings
            .iter()
            .enumerate()
            .filter(move |(i, (n, _, everyone))| n == name && (!everyone || Some(*i) == last))
            .map(|(_, (_, v, _))| v.as_str())
    }

    fn file(&mut self, mac: &Mac, path: &Path, depth: u8) -> io::Result<()> {
        if depth > 16 {
            return Err(io::Error::other("the files of sudo name each other in a circle"));
        }
        let text = String::from_utf8_lossy(&fs::read(mac.path(path))?).replace("\\\n", " ");
        for line in text.lines().map(str::trim) {
            let include = |word: &str| {
                line.strip_prefix(['@', '#'])?
                    .strip_prefix(word)?
                    .strip_prefix([' ', '\t'])
                    .map(|p| path.with_file_name(p.trim().trim_matches('"')))
            };
            if let Some(p) = include("include") {
                self.file(mac, &p, depth + 1)?;
            } else if let Some(dir) = include("includedir") {
                self.folder(mac, &dir, depth + 1)?;
            } else {
                self.line(line.split('#').next().unwrap_or_default().trim());
            }
        }
        Ok(())
    }

    fn folder(&mut self, mac: &Mac, dir: &Path, depth: u8) -> io::Result<()> {
        let entries = match fs::read_dir(mac.path(dir)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        let mut names = entries.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<io::Result<Vec<_>>>()?;
        names.sort();
        // As sudo does it, so that copies made by editors do not count.
        for name in names.iter().filter(|n| !n.contains('.') && !n.ends_with('~')) {
            self.file(mac, &dir.join(name), depth)?;
        }
        Ok(())
    }

    fn line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("Defaults") {
            let everyone = rest.starts_with([' ', '\t']);
            // What follows directly names who or what it is for.
            let rest = if everyone { rest } else { rest.split_once([' ', '\t']).map_or("", |(_, r)| r) };
            for part in parts(rest) {
                let (name, value) = part.split_once('=').unwrap_or((part, "on"));
                let (name, value) = name.trim().strip_prefix('!').map_or((name.trim(), value.trim()), |n| (n.trim(), "off"));
                self.settings.push((name.to_owned(), value.trim_matches('"').to_owned(), everyone));
            }
        } else if let Some((who, commands)) = line.split_once('=')
            && !who.contains("_Alias")
            && who.split_whitespace().next().is_some_and(|w| w != "root")
        {
            let mut free = false;
            for part in parts(commands) {
                let mut part = part;
                if part.starts_with('(') {
                    part = part.split_once(')').map_or("", |(_, p)| p).trim();
                }
                while let Some((tag, rest)) = part.split_once(':') {
                    match tag.trim() {
                        "NOPASSWD" => free = true,
                        "PASSWD" => free = false,
                        t if TAGS.contains(&t) => {}
                        _ => break,
                    }
                    part = rest.trim();
                }
                // One with ! in front is forbidden.
                if free && !part.is_empty() && !part.starts_with('!') {
                    self.free.push(part.to_owned());
                }
            }
        }
    }
}

/// Splits at commas that are not inside quotes.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    text.split(move |c| {
        quoted ^= c == '"';
        c == ',' && !quoted
    })
    .map(str::trim)
    .filter(|p| !p.is_empty())
}

//! Fixes that the app can make: one setting of one file is set or taken out. Every check names its own edits. They are
//! offered only if they are known to work: the check is run on the changed text first, and nothing else may change.

mod git;
mod json;

use crate::{Check, Mac, State};
use guardian_format::{npmrc, toml, yaml};
use serde::Serialize;
use std::{collections::HashMap, fs, io, path::PathBuf};

/// How a file is written.
#[derive(Clone, Copy)]
pub enum Form {
    /// `name=value`
    Npmrc,
    /// `name: value`, not nested.
    Yaml,
    /// `name = value` in the table with this name, or before all tables.
    Toml(&'static str),
    /// `name=value` of Java.
    Properties,
    /// `name value`, as in version 1 of Yarn.
    Words,
    /// An entry of the outer object of JSON with comments. The value is JSON, and nothing is ever taken out.
    Json,
    /// `name = value` in the section with this name of a settings file of Git. Nothing is ever taken out.
    Git(&'static str),
}

pub struct Edit {
    /// In the home folder.
    pub file: &'static str,
    pub form: Form,
    pub name: &'static str,
    /// `None` takes the setting out.
    pub value: Option<String>,
}

/// A file before and after, for whoever writes it.
#[derive(Debug)]
pub struct Change {
    pub file: PathBuf,
    /// `None` if there was no file.
    pub before: Option<String>,
    pub after: String,
}

/// What a person sees of it: only the lines of the setting, since these files can hold passwords.
#[derive(Serialize, Debug, PartialEq)]
pub struct Shown {
    pub file: String,
    pub remove: Vec<String>,
    pub add: Vec<String>,
}

impl Form {
    fn line(self, name: &str, value: &str) -> String {
        match self {
            Self::Npmrc | Self::Properties => format!("{name}={value}"),
            Self::Yaml => format!("{name}: {value}"),
            Self::Toml(_) | Self::Git(_) => format!("{name} = {value}"),
            Self::Words => format!("{name} {value}"),
            Self::Json => format!("\"{name}\": {value}"),
        }
    }

    /// Whether a line sets this. For TOML, the caller knows the table.
    fn sets(self, line: &str, name: &str) -> bool {
        // Below another name, YAML means something else.
        let line = if matches!(self, Self::Yaml) { line } else { line.trim_start() };
        let Some(rest) = line.strip_prefix(name) else { return false };
        match self {
            Self::Npmrc | Self::Toml(_) => rest.trim_start().starts_with('='),
            Self::Yaml => rest.trim_start().starts_with(':'),
            Self::Properties => rest.starts_with(['=', ':', ' ', '\t']),
            Self::Words => rest.starts_with([' ', '\t']),
            // Not written line by line, see `json` and `git`.
            Self::Json | Self::Git(_) => false,
        }
    }

    /// Everything else that the text sets.
    fn others(self, text: &str, name: &str) -> Vec<(String, String)> {
        let full = match self {
            Self::Toml(table) if !table.is_empty() => format!("{table}.{name}"),
            _ => name.to_owned(),
        };
        let all = match self {
            Self::Npmrc => npmrc(text).collect(),
            Self::Yaml => yaml(text).0,
            Self::Toml(_) => toml(text).0,
            Self::Properties | Self::Words | Self::Json | Self::Git(_) => {
                text.lines().filter(|l| !l.trim().is_empty() && !self.sets(l, name)).map(|l| (l.to_owned(), String::new())).collect()
            }
        };
        all.into_iter().filter(|(n, _)| *n != full).collect()
    }
}

/// Whether a value is one of those that a setting usually has. Something else may be a password in the wrong place.
fn usual(value: &str) -> bool {
    let bare = value.trim_matches(['"', '\'']);
    ["true", "false", "on", "off", "lenient", "allow", "all", "none", "root"].contains(&bare)
        || (bare.len() <= 12 && bare.starts_with(|c: char| c.is_ascii_digit()))
}

/// The name of the table that a line of TOML starts.
fn table(line: &str) -> Option<&str> {
    line.trim_start().strip_prefix('[')?.split_once(']').map(|(name, _)| name.trim())
}

impl Edit {
    /// A line of the file for a person to see.
    fn shown(&self, line: &str) -> String {
        let line = line.trim();
        let value = line[self.name.len()..].trim_start_matches([' ', '\t', '=', ':']);
        if usual(value) { line.to_owned() } else { format!("{}…", &line[..line.len() - value.len()]) }
    }

    /// The changed text and the lines that went. `None` if nothing changes or something else would.
    fn apply(&self, text: &str) -> Option<(String, Vec<String>)> {
        match self.form {
            Form::Json => {
                let (after, old) = json::set(text, self.name, self.value.as_deref()?)?;
                // Only the entry itself is shown, since its line can hold others.
                let shown = |old: String| self.form.line(self.name, if usual(&old) { &old } else { "…" });
                Some((after, old.map(shown).into_iter().collect()))
            }
            Form::Git(section) => {
                let (after, old) = git::set(text, section, self.name, self.value.as_deref()?)?;
                Some((after, old.map(|line| self.shown(&line)).into_iter().collect()))
            }
            _ => self.apply_to_lines(text),
        }
    }

    /// For the forms that keep one setting on one line.
    fn apply_to_lines(&self, text: &str) -> Option<(String, Vec<String>)> {
        let (mut lines, mut removed, mut place) = (Vec::new(), Vec::new(), None);
        // The tables of TOML, and where a line that is new to a table goes.
        let (mut present, mut start, mut first) = ("", None, None);
        for line in text.split_inclusive('\n') {
            if let (Form::Toml(wanted), Some(name)) = (self.form, table(line)) {
                present = name;
                first = first.or(Some(lines.len()));
                if name == wanted {
                    start = Some(lines.len() + 1);
                }
            } else if matches!(self.form, Form::Toml(wanted) if wanted != present) || !self.form.sets(line, self.name) {
            } else {
                // A value over several lines would lose only its first one.
                if line.contains(['[', '{', '|', '>']) || line.contains("\"\"\"") || line.contains("'''") || line.trim_end().ends_with('\\')
                {
                    return None;
                }
                place = Some(lines.len());
                removed.push(self.shown(line));
                continue;
            }
            lines.push(line.to_owned());
        }
        if let Some(value) = &self.value {
            let mut new = format!("{}\n", self.form.line(self.name, value));
            let place = place.unwrap_or(match self.form {
                Form::Toml("") => first.unwrap_or(lines.len()),
                Form::Toml(name) => start.unwrap_or_else(|| {
                    new = format!("{}[{name}]\n{new}", if lines.is_empty() { "" } else { "\n" });
                    lines.len()
                }),
                _ => lines.len(),
            });
            if let Some(last) = place.checked_sub(1).and_then(|i| lines.get_mut(i)).filter(|l| !l.ends_with('\n')) {
                last.push('\n');
            }
            lines.insert(place, new);
        }
        let after = lines.concat();
        (after != text && self.form.others(text, self.name) == self.form.others(&after, self.name)).then_some((after, removed))
    }
}

/// The changes that make this check good, one for each file, and how to show them. Empty if there are none that surely do,
/// or if the check is good already. No more edits are made than it takes, so a longer wait of a person is not made shorter.
pub fn plan(mac: &Mac, check: &dyn Check) -> (Vec<Change>, Vec<Shown>) {
    // A value that is set here could be weaker than what makes it good now.
    if check.run(mac).is_ok_and(|o| o.state == State::Good) {
        return Default::default();
    }
    let (mut changes, mut shown): (Vec<Change>, Vec<Shown>) = Default::default();
    let mut then = Mac {
        changed: HashMap::new(),
        root: mac.root.clone(),
        ask: mac.ask,
        home: mac.home.clone(),
        programs: mac.programs.clone(),
        wait: mac.wait,
    };
    for edit in check.edits(mac) {
        let Some(file) = mac.home(edit.file) else { break };
        let before = match fs::read_to_string(mac.path(&file)) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => break,
        };
        let now = then.changed.get(&file).or(before.as_ref()).map(String::as_str).unwrap_or_default();
        let Some((after, remove)) = edit.apply(now) else { continue };
        // Which table or section it goes into is worth knowing.
        let table = match edit.form {
            Form::Toml(t) | Form::Git(t) if !t.is_empty() => format!(" [{t}]"),
            _ => String::new(),
        };
        shown.push(Shown {
            file: format!("~/{}{table}", edit.file),
            remove,
            add: edit.value.as_deref().map(|v| edit.form.line(edit.name, v)).into_iter().collect(),
        });
        then.changed.insert(file.clone(), after.clone());
        match changes.iter_mut().find(|c| c.file == file) {
            Some(change) => change.after = after,
            None => changes.push(Change { file, before, after }),
        }
        if check.run(&then).is_ok_and(|o| o.state == State::Good) {
            return (changes, shown);
        }
    }
    Default::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(form: Form, value: Option<&'static str>, text: &str) -> Option<String> {
        Edit { file: "f", form, name: "wait", value: value.map(Into::into) }.apply(text).map(|(after, _)| after)
    }

    #[test]
    fn changes_one_setting_and_nothing_else() {
        for (form, value, before, after) in [
            (Form::Npmrc, Some("3"), "", "wait=3\n"),
            (Form::Npmrc, Some("3"), "//x/:_authToken=a", "//x/:_authToken=a\nwait=3\n"),
            (Form::Npmrc, Some("3"), "wait = 1\na=b\nwait=0\n", "a=b\nwait=3\n"),
            (Form::Npmrc, None, "a=b\n wait=1\n# wait=2\nwaiter=1\n", "a=b\n# wait=2\nwaiter=1\n"),
            (Form::Yaml, Some("3"), "a:\n  wait: 1\n", "a:\n  wait: 1\nwait: 3\n"),
            (Form::Properties, None, "wait.not=1\nwait = off\nb=1", "wait.not=1\nb=1"),
            (Form::Words, Some("true"), "wait false\n", "wait true\n"),
            (Form::Toml(""), Some("3"), "a = 1\n[t]\nwait = 1\n", "a = 1\nwait = 3\n[t]\nwait = 1\n"),
            (Form::Toml(""), Some("3"), "a = 1", "a = 1\nwait = 3\n"),
            (
                Form::Toml("t"),
                Some("3"),
                "wait = 1\n[t] # mine\na = 1\n[u]\nwait = 2\n",
                "wait = 1\n[t] # mine\nwait = 3\na = 1\n[u]\nwait = 2\n",
            ),
            (Form::Toml("t"), Some("3"), "[t]\nwait = 1\n", "[t]\nwait = 3\n"),
            (Form::Toml("t"), Some("3"), "[u]\na = 1", "[u]\na = 1\n\n[t]\nwait = 3\n"),
            (Form::Toml("t"), Some("3"), "", "[t]\nwait = 3\n"),
        ] {
            assert_eq!(apply(form, value, before).as_deref(), Some(after), "{before:?}");
        }
        let shown = |line: &str| Edit { file: "f", form: Form::Npmrc, name: "wait", value: None }.apply(line).unwrap().1;
        assert_eq!((shown(" wait = 1 day\n"), shown("wait=hunter2\n")), (vec!["wait = 1 day".to_owned()], vec!["wait=…".to_owned()]));
        assert_eq!(apply(Form::Npmrc, Some("3"), "wait=3\n"), None, "nothing to do");
        assert_eq!(apply(Form::Npmrc, None, "a=b\n"), None);
        assert_eq!(apply(Form::Toml("t"), Some("3"), "[t]\nwait = [\n  1,\n]\nb = 2\n"), None, "the rest of the value would be left");
    }
}

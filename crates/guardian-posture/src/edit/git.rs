//! Sets one value in a section of a settings file of Git. Everything else stays as it is written.

use guardian_format::gitconfig::{self, Entry};

/// What Git reads from the entries, apart from those of this key.
fn others(entries: &[Entry], key: &str) -> Vec<(String, Option<String>)> {
    entries.iter().filter(|e| e.key() != key).map(|e| (e.key(), e.value.clone())).collect()
}

fn unended(line: &str) -> bool {
    line.trim_end_matches(['\r', '\n']).ends_with('\\')
}

/// The file with this value for `section.name`, and the line that it takes the place of. `None` if the file cannot be
/// changed for certain, or nothing would change.
pub(super) fn set(text: &str, section: &str, name: &str, value: &str) -> Option<(String, Option<String>)> {
    let before = gitconfig::read(text);
    if before.error.is_some() {
        return None;
    }
    let key = format!("{section}.{name}").to_ascii_lowercase();
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let mut old = None;
    if let Some(entry) = before.entries.iter().rev().find(|e| e.key() == key) {
        let line = lines.get_mut(entry.line - 1)?;
        let written = line.trim_end_matches(['\r', '\n']);
        let own = written.trim_start();
        // Only a line of its own that does not go on.
        if !own.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)) || unended(written) {
            return None;
        }
        let new = format!("{}{name} = {value}{}", &written[..written.len() - own.len()], &line[written.len()..]);
        old = Some(own.to_owned());
        *line = new;
    } else if let Some(last) = before.entries.iter().rev().find(|e| e.section.name == section && e.section.subsection.is_none()) {
        // After the last entry of the section, which may go on over several lines.
        let mut at = last.line - 1;
        while unended(lines.get(at)?) {
            at += 1;
        }
        let line = lines.get_mut(at)?;
        if !line.ends_with('\n') {
            line.push_str(end);
        }
        lines.insert(at + 1, format!("\t{name} = {value}{end}"));
    } else {
        // The new lines would become part of the last one.
        if lines.last().is_some_and(|l| unended(l)) {
            return None;
        }
        if let Some(line) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
            line.push_str(end);
        }
        lines.push(format!("[{section}]{end}\t{name} = {value}{end}"));
    }
    let after = lines.concat();
    let now = gitconfig::read(&after);
    let set = now.entries.iter().rev().find(|e| e.key() == key)?.value.as_deref();
    let same = now.error.is_none() && set == Some(value) && others(&before.entries, &key) == others(&now.entries, &key);
    (after != text && same).then_some((after, old))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_one_value_of_one_section() {
        for (before, after) in [
            ("", Some("[s]\n\tn = v\n")),
            ("[a]\r\n\tb = c", Some("[a]\r\n\tb = c\r\n[s]\r\n\tn = v\r\n")),
            ("[S]\n  N=old # why\n[a]\n", Some("[S]\n  n = v\n[a]\n")),
            ("[s \"x\"]\n\tn = old\n", Some("[s \"x\"]\n\tn = old\n[s]\n\tn = v\n")),
            ("[s]\n\tm = a \\\n b\n[a]\n", Some("[s]\n\tm = a \\\n b\n\tn = v\n[a]\n")),
            ("[s] m = a\n", Some("[s] m = a\n\tn = v\n")),
            ("[s]\n\tn = old\n[s]\n\tm = 1\n", Some("[s]\n\tn = v\n[s]\n\tm = 1\n")),
            ("[s] n = old\n", None),
            ("[s]\n\tn = a \\\n b\n", None),
            ("[a]\n\tb = c \\\n", None),
            ("[s]\n\tn = v\n", None),
            ("[", None),
        ] {
            assert_eq!(set(before, "s", "n", "v").map(|(text, _)| text).as_deref(), after, "{before:?}");
        }
        assert_eq!(set("[s]\n\tn = old\n", "s", "n", "v").and_then(|(_, old)| old).as_deref(), Some("n = old"));
    }
}

//! Stops what a change adds that does not pin one version. Each sort of file has its rule elsewhere: the ecosystems for
//! their manifests, and the ones below for workflows, commands and container images. This compares what is open after the change with
//! what was open before, so a line that only moved or got a comma is not new.

mod actions;
mod commands;
mod images;

use crate::{Finding, diff::File, git::Git};
use guardian_registry::{ALL, Ecosystem, Open};
use std::{collections::HashMap, io, ops::Range};

/// One sort of file that states versions.
trait Rule: Sync {
    /// What a finding of it is called.
    fn kind(&self) -> &'static str;
    fn reads(&self, path: &str) -> bool;
    fn open(&self, path: &str, text: &str) -> Vec<Open>;
}

struct Manifest(&'static dyn Ecosystem);

impl Rule for Manifest {
    fn kind(&self) -> &'static str {
        "unpinned dependency"
    }
    fn reads(&self, path: &str) -> bool {
        self.0.declares(path)
    }
    fn open(&self, path: &str, text: &str) -> Vec<Open> {
        self.0.unpinned(path, text)
    }
}

/// Larger files are not manifests, and of all of them together no more than this is read.
const BIG: usize = 2 << 20;
const MOST: u64 = 16 << 20;
/// Folders that hold the code of others, as they wrote it.
const OF_OTHERS: [&str; 4] = ["node_modules", "vendor", "Pods", ".build"];

/// Adds what the files open up anew. What a revision in `elsewhere` already has, in the same file, is not new. When it
/// cannot be done, only that is told, so that what else was found still counts.
pub fn check(git: &Git, files: &[File], elsewhere: &[&str], findings: &mut Vec<Finding>, notes: &mut Vec<String>) {
    if compare(git, files, elsewhere, findings, notes).is_err() {
        notes.push("The versions could not be checked.".into());
    }
}

fn compare(git: &Git, files: &[File], elsewhere: &[&str], findings: &mut Vec<Finding>, notes: &mut Vec<String>) -> io::Result<()> {
    let manifests: Vec<Manifest> = ALL.iter().map(|&e| Manifest(e)).collect();
    let mut rules: Vec<&dyn Rule> = manifests.iter().map(|m| m as &dyn Rule).collect();
    rules.extend([&actions::Actions as &dyn Rule, &commands::Commands, &images::Images]);
    let claimed: Vec<(&File, Vec<&dyn Rule>)> = files
        .iter()
        .filter(|f| f.blob.len() >= 40 && !f.path.contains('\n') && !f.path.split('/').any(|p| OF_OTHERS.contains(&p)))
        .map(|f| (f, rules.iter().copied().filter(|r| r.reads(&f.path)).collect::<Vec<_>>()))
        .filter(|(_, rules)| !rules.is_empty())
        .collect();
    if claimed.is_empty() {
        return Ok(());
    }
    // Every version of every file, asked for with a single run of Git: the new one first.
    let mut ask = String::new();
    for (file, _) in &claimed {
        ask.push_str(&format!("{}\n{}\n", file.blob, file.before));
        elsewhere.iter().for_each(|at| ask.push_str(&format!("{at}:{}\n", file.path)));
    }
    let (out, cut) = git.read(&["cat-file", "--batch"], ask.into_bytes(), MOST)?;
    let mut answers = Answers(&out);
    let mut unread = 0;
    for (file, rules) in claimed {
        let now = answers.next();
        let before: Vec<_> = (0..=elsewhere.len()).map(|_| answers.next()).collect();
        // Without what was there before, everything would look new.
        let (Some(Some(now)), true) = (now, before.iter().all(Option::is_some)) else {
            unread += 1;
            continue;
        };
        let added: Vec<Range<usize>> =
            file.added.iter().map(|(first, text)| *first..first + text.bytes().filter(|&b| b == b'\n').count()).collect();
        for rule in rules {
            // For each definition, how often one of the earlier versions has it.
            let mut had: HashMap<(String, String), usize> = HashMap::new();
            for text in before.iter().flatten().flatten() {
                let mut here: HashMap<(String, String), usize> = HashMap::new();
                rule.open(&file.path, text).into_iter().for_each(|o| *here.entry((o.name, o.spec)).or_default() += 1);
                here.into_iter().for_each(|(key, count)| {
                    let most = had.entry(key).or_default();
                    *most = (*most).max(count);
                });
            }
            let mut open = rule.open(&file.path, &now);
            // Those on lines that the change did not touch are taken to be the old ones.
            open.sort_by_key(|o| added.iter().any(|lines| lines.contains(&o.line)));
            for found in open {
                match had.get_mut(&(found.name.clone(), found.spec.clone())).filter(|left| **left > 0) {
                    Some(left) => *left -= 1,
                    None => findings.push(finding(&file.path, rule.kind(), &found)),
                }
            }
        }
    }
    if unread > 0 || cut {
        notes.push("Some files that state versions are too large to be checked for open ones.".into());
    }
    Ok(())
}

/// What `cat-file --batch` answers, one after the other.
struct Answers<'a>(&'a [u8]);

impl Answers<'_> {
    /// The content of the next one, or nothing inside if there is no such file. `None` if it cannot be read in full.
    fn next(&mut self) -> Option<Option<String>> {
        let end = self.0.iter().position(|&b| b == b'\n')?;
        let header = String::from_utf8_lossy(&self.0[..end]);
        self.0 = &self.0[end + 1..];
        if header.ends_with(" missing") || header.ends_with(" ambiguous") {
            return Some(None);
        }
        let size: usize = header.rsplit(' ').next()?.parse().ok()?;
        let content = self.0.get(..size)?;
        self.0 = self.0.get(size + 1..).unwrap_or_default();
        // Some editors start a file with a mark, which no reader of a manifest minds.
        (size <= BIG).then(|| Some(String::from_utf8_lossy(content).trim_start_matches('\u{feff}').to_owned()))
    }
}

/// An address may carry a user and password, which are not for showing.
fn without_login(text: &str) -> String {
    let Some(start) = text.find("://").map(|i| i + 3) else { return text.to_owned() };
    let end = text[start..].find(['/', '?', '#', ' ']).map_or(text.len(), |i| start + i);
    let host = text[start..end].rfind('@').map_or(start, |i| start + i + 1);
    format!("{}{}", &text[..start], &text[host..])
}

/// The name and what it asks for, short enough for a line. The end of each says the most.
fn hint(name: &str, spec: &str) -> String {
    let end = |text: &str, most: usize| {
        let count = text.chars().count();
        if count <= most { text.to_owned() } else { format!("…{}", text.chars().skip(count - most + 1).collect::<String>()) }
    };
    let clean = |text: &str| without_login(text).chars().filter(|c| !c.is_control()).collect::<String>();
    let spec = end(&clean(spec), 24);
    format!("{} {spec}", end(&clean(name), 47 - spec.chars().count()))
}

fn finding(file: &str, kind: &'static str, open: &Open) -> Finding {
    // What a person lets through is this definition, so another version of it asks again.
    let identity = format!("unpinned\0{}\0{}", open.name, open.spec);
    Finding::new(file, open.line, kind, hint(&open.name, &open.spec), true, identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_is_short_and_shows_no_login() {
        assert_eq!(hint("lodash", "^4.0.0"), "lodash ^4.0.0");
        assert_eq!(hint("x", "git+https://user:secret@example.org/a.git"), "x …tps://example.org/a.git");
        let long = hint("@a-very-long-organisation/and-an-even-longer-name", "^1.0.0");
        assert!(long.chars().count() <= 48 && long.ends_with("longer-name ^1.0.0"), "{long}");
    }
}

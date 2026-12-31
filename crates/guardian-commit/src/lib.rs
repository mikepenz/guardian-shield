//! Checks what a commit adds, before it is made or as Git records it: secrets, and definitions that do not pin one
//! version. Nothing leaves the Mac, and a secret never leaves this program: what is told is where it is and what sort it
//! is.

mod allow;
mod diff;
mod git;
mod history;
mod pins;
mod scan;

pub use allow::{Allowed, Ids};
pub use git::Git;

use std::io;

#[derive(Debug, Clone)]
pub struct Finding {
    /// As Git names it.
    pub file: String,
    /// Counted from 1, or 0 for the file as a whole.
    pub line: usize,
    pub kind: &'static str,
    /// The public start of a token and its end, or the name of a setting, to know which one is meant.
    pub hint: String,
    /// Stops the commit. Otherwise it is only a warning.
    pub stop: bool,
    secret: String,
}

impl Finding {
    fn new(file: &str, line: usize, kind: &'static str, hint: String, stop: bool, secret: String) -> Self {
        Self { file: file.to_owned(), line, kind, hint, stop, secret }
    }
}

#[derive(Debug, Default)]
pub struct Check {
    pub findings: Vec<Finding>,
    /// What could not be checked.
    pub notes: Vec<String>,
}

/// While these exist, a commit takes over what others made.
const COMING_IN: [&str; 3] = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REBASE_HEAD"];

/// What is staged for the next commit. `by_name` also warns about what only the name of a setting gives away, and
/// `pinned` stops what does not pin one version.
pub fn staged(git: &Git, by_name: bool, pinned: bool) -> io::Result<Check> {
    let change = diff::read(git, &["diff", "--cached"])?;
    let mut findings = scan::files(&change.files, by_name);
    if findings.iter().any(|f| f.stop) {
        // What the other side of a merge brings in is not new.
        let known = history::holds(git, &COMING_IN, &findings)?;
        for (finding, known) in findings.iter_mut().zip(known) {
            finding.stop &= !known;
        }
    }
    let mut notes = change.notes;
    if pinned {
        // What the other side of a merge brings in is not new here either.
        pins::check(git, &change.files, &COMING_IN, &mut findings, &mut notes);
    }
    Ok(Check { findings, notes })
}

/// A commit of this person made more than this many seconds ago is not one that is being made now.
const JUST: i64 = 600;
/// More new commits at once are an import of some kind, not work.
const MOST: usize = 50;

/// The stricter check, as Git is about to move a branch: `updates` are its lines of old value, new value and name.
/// Only commits are checked that this person just made and that exist nowhere yet, on the branch that is checked out.
/// Where that is in doubt, nothing is stopped.
pub fn updates(git: &Git, updates: &str, now: i64, pinned: bool) -> io::Result<Check> {
    let is_id = |id: &str| id.len() >= 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0');
    let moves: Vec<(&str, &str, &str)> = updates
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, ' ');
            Some((parts.next()?, parts.next()?, parts.next()?))
        })
        .filter(|(old, new, name)| is_id(new) && old != new && (*name == "HEAD" || name.starts_with("refs/heads/")))
        .collect();
    // Commits are made on the branch that is checked out. A fetch into another branch is none.
    let branch =
        if moves.iter().any(|m| m.2 != "HEAD") { git.text(&["symbolic-ref", "-q", "HEAD"]).unwrap_or_default() } else { String::new() };
    let moves: Vec<_> = moves.into_iter().filter(|m| m.2 == "HEAD" || m.2 == branch).collect();
    let mut check = Check::default();
    if moves.is_empty() {
        return Ok(check);
    }
    // Not reachable from any branch, tag or earlier position, nor just fetched.
    let mut args = vec!["rev-list", "--ignore-missing", "--no-commit-header", "--format=%H%x09%ct%x09%ce%x09%P", "--max-count=51"];
    args.extend(moves.iter().map(|m| m.1));
    args.extend(["--not", "--all", "--reflog", "FETCH_HEAD"]);
    let new = git.text(&args)?;
    let new: Vec<Vec<&str>> = new.lines().map(|l| l.split('\t').collect()).collect();
    if new.len() > MOST {
        check.notes.push("Many commits arrived at once, so they were not checked.".into());
        return Ok(check);
    }
    // A repository without any branch yet, that gets several commits, is being cloned.
    if new.len() > 1 && git.text(&["for-each-ref", "--count=1"])?.is_empty() {
        return Ok(check);
    }
    let recent: Vec<_> = new.into_iter().filter(|c| c.len() == 4 && c[1].parse::<i64>().is_ok_and(|at| (now - at).abs() <= JUST)).collect();
    if recent.is_empty() {
        return Ok(check);
    }
    let ident = git.text(&["var", "GIT_COMMITTER_IDENT"])?;
    let email = ident.split_once('<').and_then(|(_, e)| e.split_once('>')).map_or("", |e| e.0);
    for commit in recent.iter().filter(|c| c[2] == email) {
        let parents: Vec<&str> = commit[3].split_whitespace().collect();
        let change = match parents.first() {
            Some(parent) => diff::read(git, &["diff-tree", "-r", parent, commit[0]])?,
            None => diff::read(git, &["diff-tree", "-r", "--root", "--no-commit-id", commit[0]])?,
        };
        let mut findings = scan::files(&change.files, false);
        findings.retain(|f| f.stop);
        // What a rebase, a merge or an amended commit takes over was there before.
        let mut before = vec!["ORIG_HEAD", "FETCH_HEAD"];
        before.extend(COMING_IN);
        before.extend(&parents);
        before.extend(moves.iter().map(|m| m.0).filter(|old| is_id(old)));
        if !findings.is_empty() {
            let mut from = vec!["--all", "--reflog"];
            from.extend(&before);
            let known = history::holds(git, &from, &findings)?;
            check.findings.extend(findings.into_iter().zip(known).filter(|(_, known)| !known).map(|(f, _)| f));
        }
        if pinned {
            pins::check(git, &change.files, &before, &mut check.findings, &mut check.notes);
        }
    }
    Ok(check)
}

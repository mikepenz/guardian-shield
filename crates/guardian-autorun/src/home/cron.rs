//! The jobs in the crontab of the person.

use crate::entry::{Command, Entry, Scope, Trigger};
use std::path::{Path, PathBuf};

/// The schedule and the command of a line. `None` for blank lines, comments and variables.
fn job(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let fields = if line.starts_with('@') { 1 } else { 5 };
    let mut rest = line;
    for _ in 0..fields {
        let (field, after) = rest.split_once(char::is_whitespace)?;
        // A variable, such as `MAILTO=a`, is not a schedule.
        if field.contains('=') {
            return None;
        }
        rest = after.trim_start();
    }
    (!rest.is_empty()).then(|| (line[..line.len() - rest.len()].trim_end(), rest))
}

pub fn read(crontab: &str, home: &Path) -> Vec<Entry> {
    let jobs = crontab.lines().enumerate().filter_map(|(at, line)| Some((at, line, job(line)?)));
    jobs.map(|(at, line, (schedule, command))| Entry {
        source: "cron",
        trigger: Trigger::Login,
        file: PathBuf::from("crontab -l"),
        line: at + 1,
        title: format!("cron job, {schedule}"),
        command: Command::Shell(command.to_owned()),
        written: line.to_owned(),
        folder: home.to_owned(),
        name: None,
        scope: Scope::Home,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_jobs_from_the_rest() {
        let text = "# c\nMAILTO=a@b\nPATH = /x\n\n*/5 * * * * make  x\n@reboot  ~/a.sh --b\n1 2 3\n";
        let told: Vec<_> = read(text, Path::new("/h")).into_iter().map(|e| (e.line, e.title, e.command.text())).collect();
        assert_eq!(
            told,
            [(5, "cron job, */5 * * * *".to_owned(), "make  x".to_owned()), (6, "cron job, @reboot".to_owned(), "~/a.sh --b".to_owned()),]
        );
    }
}

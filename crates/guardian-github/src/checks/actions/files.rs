use super::on;
use crate::{
    Problem, State,
    checks::{Check, Found, count, few},
    repo::Repo,
    shown,
    workflows::{Flaw, Severity, Workflows, read_workflow},
};
use std::collections::BTreeMap;

/// What the workflows and actions themselves do.
pub struct Files;

impl Check for Files {
    fn id(&self) -> &'static str {
        "actions-files"
    }
    fn title(&self) -> &'static str {
        "What the workflows do"
    }
    fn why(&self) -> &'static str {
        "A workflow can hand a stranger's text to a shell, or give its token and secrets to code that nobody checked."
    }
    fn page(&self) -> &'static str {
        "tree/HEAD/.github/workflows"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        if on(repo)?.is_none() {
            return Ok(None);
        }
        let workflows = repo.workflows()?;
        if workflows.runnable().next().is_none() && workflows.unread == 0 {
            return Ok(None);
        }
        let Some(scan) = repo.scanner else { return Ok(Some(basic(workflows, "zizmor, if installed, checks much more."))) };
        Ok(Some(match scan(&workflows.files) {
            Ok(flaws) => thorough(repo, workflows, &flaws),
            Err(e) => basic(workflows, &format!("zizmor could not check them: {}.", shown(&e.to_string()))),
        }))
    }
}

fn unread(workflows: &Workflows) -> Option<String> {
    (workflows.unread > 0).then(|| format!("{} could not be read.", count(workflows.unread, "file")))
}

fn thorough(repo: &Repo, workflows: &Workflows, flaws: &[Flaw]) -> Found {
    let n = |s| flaws.iter().filter(|f| f.severity == s).count();
    let (high, medium, low) = (n(Severity::High), n(Severity::Medium), n(Severity::Low));
    let details = few(by_rule(flaws));
    let state = match (high, medium + low) {
        (0, 0) => {
            return match unread(workflows) {
                Some(why) => Found::unknown(why),
                None => Found::good(format!("zizmor found no problem in {}.", count(workflows.files.len(), "file"))).details(details),
            };
        }
        (0, _) => State::Weak,
        _ => State::Bad,
    };
    let text = format!("zizmor found {}: {high} high, {medium} medium, {low} low.", count(high + medium + low, "problem"));
    let fix = "Change the workflows. The command shows each problem and how to solve it, also with checks that need GitHub. Like this check, it does not use the zizmor settings of the repository.";
    // Without `--no-config` the command would leave out what the settings of the repository switch off, and seem to disagree.
    Found::new(state, text, fix).details(details).command(format!("GH_TOKEN=$(gh auth token) zizmor --no-config {}", repo.name))
}

/// One line for each kind of problem, the worst first, with the first places where it is.
fn by_rule(flaws: &[Flaw]) -> Vec<String> {
    const PLACES: usize = 3;
    let mut kinds: BTreeMap<(Severity, &str, &str), Vec<String>> = BTreeMap::new();
    for f in flaws {
        let file = f.file.rsplit('/').next().unwrap_or_default();
        kinds.entry((f.severity, &f.rule, &f.text)).or_default().push(format!("{file}:{}", f.line));
    }
    kinds
        .into_iter()
        .map(|((severity, rule, text), mut places)| {
            let more = places.len().saturating_sub(PLACES);
            places.truncate(PLACES);
            let more = if more == 0 { String::new() } else { format!(" and {more} more") };
            format!("{}: {text} ({rule}) in {}{more}", format!("{severity:?}").to_lowercase(), places.join(", "))
        })
        .collect()
}

fn basic(workflows: &Workflows, more: &str) -> Found {
    let (mut details, mut worst) = (Vec::new(), State::Weak);
    for file in workflows.runnable() {
        let seen = read_workflow(&file.text);
        let path = shown(&file.path);
        for line in &seen.write_all {
            worst = State::Bad;
            details.push(format!("{path}:{line} gives its token every right (write-all)"));
        }
        for line in &seen.pull_request_target {
            details.push(format!("{path}:{line} runs for pull requests of strangers with your rights (pull_request_target)"));
        }
        for u in seen.uses.iter().filter(|u| !u.pinned()) {
            details.push(shown(&format!("{path}:{} uses {}@{}, which can change", u.line, u.action, u.reference)));
        }
        if !seen.permissions && path.starts_with(".github/workflows/") {
            details.push(format!("{path} does not limit what its token may do (no `permissions:`)"));
        }
    }
    let of = count(workflows.files.len(), "file");
    if details.is_empty() {
        return match unread(workflows) {
            Some(why) => Found::unknown(why),
            None => Found::good(format!("A basic check of {of} found nothing. {more}")),
        };
    }
    let text = format!("A basic check of {of} found {}. {more}", count(details.len(), "problem"));
    Found::new(worst, text, "Change the workflows where it says.").details(few(details))
}

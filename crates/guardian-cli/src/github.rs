//! `guardian github`: how well the repositories of this person are set up. Asks GitHub with their `gh`, and changes
//! nothing. The service is not involved, so agents that ask the service learn nothing of it.

use guardian_github::{Client, Finding, Problem, QUESTIONS, Report, State};
use serde_json::json;
use std::{
    error::Error,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// How many repositories are looked at at once.
const AT_ONCE: usize = 4;

/// `what` is what follows `github`.
pub fn run(what: &[&str], flags: &[String]) -> Result<(), Box<dyn Error>> {
    let as_json = flags.iter().any(|f| f == "--json");
    let all = flags.iter().any(|f| f == "--all");
    let client = || Client::of(&std::env::home_dir().ok_or("no home folder")?).map_err(Box::<dyn Error>::from);
    match what {
        [] => list(&client()?, as_json),
        ["audit", names @ ..] if all == names.is_empty() => audit(&client()?, names, as_json),
        _ => Err("Give the repositories as owner/name, or --all: guardian github audit owner/name".into()),
    }
}

fn list(client: &Client, as_json: bool) -> Result<(), Box<dyn Error>> {
    let all = client.repositories()?;
    if as_json {
        println!("{}", json!({ "repositories": all }));
        return Ok(());
    }
    for r in &all {
        let about = [(r.private, "private"), (r.fork, "fork"), (r.archived, "archived")];
        let about: Vec<&str> = about.iter().filter_map(|(is, word)| is.then_some(*word)).collect();
        println!("{}{}{}", r.name, if about.is_empty() { "" } else { "  " }, about.join(", "));
    }
    println!("\n{} repositories. To check some: guardian github audit owner/name, or --all (without forks and archived ones).", all.len());
    Ok(())
}

/// Ends with a failure if anything is not safe or could not be asked at all, so that scripts notice.
fn audit(client: &Client, names: &[&str], as_json: bool) -> Result<(), Box<dyn Error>> {
    let names: Vec<String> = if names.is_empty() {
        let own: Vec<String> = client.repositories()?.into_iter().filter(|r| !r.fork && !r.archived).map(|r| r.name).collect();
        eprintln!("{} repositories, about {} questions to GitHub, which answers 5000 an hour.", own.len(), own.len() * QUESTIONS);
        own
    } else {
        names.iter().map(|n| (*n).to_owned()).collect()
    };
    let done = each(&names, |name| client.audit(name));

    let mut failed = false;
    let mut reports = Vec::new();
    let mut errors = Vec::new();
    for (name, result) in names.iter().zip(done) {
        match result {
            Some(Ok(report)) => {
                failed |= report.findings.iter().any(|f| f.outcome.state == State::Bad);
                reports.push(report);
            }
            Some(Err(e)) => errors.push((name, e.to_string())),
            None => errors.push((name, "not asked".into())),
        }
    }
    if as_json {
        let errors: Vec<_> = errors.iter().map(|(name, why)| json!({ "repository": name, "error": why })).collect();
        println!("{}", json!({ "reports": reports, "errors": errors }));
    } else {
        reports.iter().for_each(|r| print!("{}", text(r)));
        for (name, why) in &errors {
            println!("\n{}: {why}.", printable(name));
        }
    }
    if failed || !errors.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

/// Each in its place. `None` for those that were not asked because asking was of no use any more.
fn each(names: &[String], audit: impl Fn(&str) -> Result<Report, Problem> + Sync) -> Vec<Option<Result<Report, Problem>>> {
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let done: Vec<Mutex<Option<Result<Report, Problem>>>> = names.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(names.len()) {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(at) else { break };
                    let result = audit(name);
                    if result.as_ref().is_err_and(Problem::ends_all) {
                        stop.store(true, Ordering::Relaxed);
                    }
                    *done[at].lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                }
            });
        }
    });
    done.into_iter().map(|d| d.into_inner().unwrap_or_else(|e| e.into_inner())).collect()
}

/// Names come from the command line or from GitHub.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The worst first. What is good is only counted.
fn text(report: &Report) -> String {
    let of = |state| report.findings.iter().filter(move |f: &&Finding| f.outcome.state == state && !f.manual);
    let mut out = format!(
        "\n{}{}: {} not safe, {} could be safer, {} good, {} not checked\n",
        report.repository,
        if report.private { " (private)" } else { "" },
        of(State::Bad).count(),
        of(State::Weak).count(),
        of(State::Good).count(),
        of(State::Unknown).count(),
    );
    let by_hand = report.findings.iter().filter(|f| f.manual);
    for (word, f) in [("NOT SAFE", State::Bad), ("weak", State::Weak), ("unknown", State::Unknown)]
        .into_iter()
        .flat_map(|(word, state)| of(state).map(move |f| (word, f)))
        .chain(by_hand.map(|f| ("by hand", f)))
    {
        out += &format!("\n  {word:8} {}: {}\n", f.title, f.outcome.text);
        for line in &f.details {
            out += &format!("             {line}\n");
        }
        if !f.outcome.fix.is_empty() {
            out += &format!("           {}\n           {}\n", f.outcome.fix, f.link);
        }
        // Flush left, so that it can be copied as it is.
        if !f.command.is_empty() {
            out += &format!("\n{}\n", f.command);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_asking_is_of_no_use_the_rest_is_not_asked() {
        let names: Vec<String> = (0..50).map(|n| format!("me/r{n}")).collect();
        let done = each(&names, |name| match name {
            "me/r0" => Err(Problem::RateLimited),
            _ => {
                std::thread::sleep(std::time::Duration::from_millis(5));
                Err(Problem::NotAdmin)
            }
        });
        assert_eq!(done[0].as_ref().map(|r| r.as_ref().err()), Some(Some(&Problem::RateLimited)));
        assert!(done[49].is_none());
    }
}

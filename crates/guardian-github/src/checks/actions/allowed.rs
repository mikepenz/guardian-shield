use super::settings;
use crate::{
    Problem,
    checks::{Check, Found, count, few, gh},
    repo::Repo,
    shown,
    workflows::{Use, read_workflow},
};
use std::collections::BTreeMap;

pub struct Allowed;

impl Check for Allowed {
    fn id(&self) -> &'static str {
        "actions-allowed"
    }
    fn title(&self) -> &'static str {
        "Which actions may run"
    }
    fn why(&self) -> &'static str {
        "An action runs with the rights and secrets of your workflow. With “Allow all actions”, one changed line is enough to run anyone's code."
    }
    fn page(&self) -> &'static str {
        "settings/actions"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let now = settings(repo)?;
        if now["enabled"] != true {
            return Ok(Some(Found::good("GitHub Actions are turned off.")));
        }
        const FIX: &str = "Allow only GitHub's actions, your own and the ones that you name.";
        Ok(Some(match now["allowed_actions"].as_str() {
            Some("local_only") => Found::good("Only actions from your own repositories may run."),
            Some("selected") => {
                let chosen = repo.need("actions/permissions/selected-actions")?;
                let patterns: Vec<&str> = chosen["patterns_allowed"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).collect();
                let any = |p: &&&str| !p.starts_with('!') && p.split('@').next().unwrap_or_default().split('/').all(|part| part == "*");
                let open: Vec<String> = patterns.iter().filter(any).map(|p| shown(p)).collect();
                if open.is_empty() {
                    let verified = if chosen["verified_allowed"] == true { ", verified creators'" } else { "" };
                    Found::good(format!("Only chosen actions may run: GitHub's, your own{verified} and {} named.", patterns.len()))
                } else {
                    Found::weak("The list of allowed actions has an entry that matches every action.", FIX).details(open)
                }
            }
            Some("all") => {
                let text = "Any action by anyone may run (“Allow all actions”, the default).";
                match narrow(repo, now["sha_pinning_required"] == true) {
                    Ok((command, used)) => Found::bad(
                        text,
                        format!(
                            "{FIX} The command names the {} that your workflows use now. Actions that those use have to be named too.",
                            count(used.len(), "action of others")
                        ),
                    )
                    .command(command)
                    .details(few(used)),
                    Err((why, used)) => Found::bad(text, format!("{FIX} {why}")).details(few(used)),
                }
            }
            _ => Found::unknown("GitHub gave an answer about allowed actions that is not known."),
        }))
    }
}

/// The command that allows only what the workflows use now, and those actions. Without one, why.
fn narrow(repo: &Repo, pinned: bool) -> Result<(String, Vec<String>), (String, Vec<String>)> {
    let unread = "Its workflows could not all be read, so there is no command: name every action that they use, or they stop.";
    let workflows = repo.workflows().map_err(|_| (unread.to_owned(), Vec::new()))?;
    let own = |owner: &str| ["actions", "github", repo.name.owner.as_str()].iter().any(|o| o.eq_ignore_ascii_case(owner));
    let others: BTreeMap<String, Use> = workflows
        .runnable()
        .flat_map(|f| read_workflow(&f.text).uses)
        .filter(|u| !own(u.action.split('/').next().unwrap_or_default()))
        .map(|u| (shown(&format!("{}@{}", u.action, u.reference)), u))
        .collect();
    let used: Vec<String> = others.keys().cloned().collect();
    if workflows.unread > 0 {
        return Err((unread.into(), used));
    }
    if repo.private && !used.is_empty() {
        return Err(("GitHub applies a list of single actions to public repositories only, so these would stop.".into(), used));
    }
    if !others.values().all(Use::plain) {
        return Err(("Some names in the workflows are unusual, so there is no command. Name them on GitHub.".into(), used));
    }
    let patterns: String = others.values().map(|u| format!(" \\\n  -f 'patterns_allowed[]={}@{}'", u.action, u.reference)).collect();
    let command = format!(
        "{} && \\\n{}{patterns}",
        gh("PUT", repo, "actions/permissions", &format!("-F enabled=true -f allowed_actions=selected -F sha_pinning_required={pinned}")),
        gh("PUT", repo, "actions/permissions/selected-actions", "-F github_owned_allowed=true -F verified_allowed=true"),
    );
    Ok((command, used))
}

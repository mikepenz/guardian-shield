use super::{allowed_now, on};
use crate::{
    Problem,
    checks::{Check, Found, count, few, gh},
    repo::Repo,
    shown,
    workflows::read_workflow,
};

pub struct Pinned;

impl Check for Pinned {
    fn id(&self) -> &'static str {
        "actions-pinned"
    }
    fn title(&self) -> &'static str {
        "Actions pinned to a commit"
    }
    fn why(&self) -> &'static str {
        "A tag such as v4 can be moved to other code by whoever controls the action, or by whoever took over their account."
    }
    fn page(&self) -> &'static str {
        "settings/actions"
    }
    fn run(&self, repo: &Repo) -> Result<Option<Found>, Problem> {
        let Some(now) = on(repo)? else { return Ok(None) };
        if now["sha_pinning_required"] == true {
            return Ok(Some(Found::good("Actions have to be pinned to a full commit SHA.")));
        }
        let loose: Vec<String> = repo
            .workflows()
            .map(|w| {
                w.runnable()
                    .flat_map(|f| {
                        read_workflow(&f.text)
                            .uses
                            .into_iter()
                            .filter(|u| !u.pinned())
                            .map(|u| shown(&format!("{}:{} {}@{}", f.path, u.line, u.action, u.reference)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let fix = if loose.is_empty() {
            "Turn on “Require actions to be pinned to a full-length commit SHA”.".to_owned()
        } else {
            format!(
                "Pin {} first, or the workflows that use them fail. The tool pinact does it. Then turn the requirement on.",
                count(loose.len(), "place")
            )
        };
        let command = gh(
            "PUT",
            repo,
            "actions/permissions",
            &format!("-F enabled=true -f allowed_actions={} -F sha_pinning_required=true", allowed_now(&now)),
        );
        Ok(Some(
            Found::bad("Actions may be used by a tag or branch, which can change under you.", fix).command(command).details(few(loose)),
        ))
    }
}

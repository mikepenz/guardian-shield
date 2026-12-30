//! A GitHub made of answers, for the tests of the checks.

use crate::{Client, Gh, Problem, Report, State, program::Ran, workflows::Flaw};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// What GitHub answers below the address of the repository `me/app`. What is not named there does not exist.
#[derive(Clone)]
struct Hub {
    info: Value,
    answers: HashMap<String, (u16, Value)>,
}

const SHA: &str = "3d3c42e5aac5ba805825da76410c181273ba90b1";

impl Hub {
    fn set(mut self, rest: &str, status: u16, body: Value) -> Self {
        self.answers.insert(rest.into(), (status, body));
        self
    }

    fn file(self, path: &str, text: &str) -> Self {
        let body = json!({ "size": text.len(), "encoding": "base64", "content": STANDARD.encode(text) });
        self.set(&format!("contents/{path}"), 200, body)
    }

    fn workflow(self, text: &str) -> Self {
        self.set("contents", 200, json!([{ "name": ".github", "type": "dir" }]))
            .set("contents/.github", 200, json!([{ "name": "workflows", "type": "dir" }]))
            .set("contents/.github/workflows", 200, json!([{ "name": "ci.yml", "type": "file" }]))
            .file(".github/workflows/ci.yml", text)
    }

    /// Everything as it should be.
    fn safe() -> Self {
        let on = json!({ "status": "enabled" });
        let hub = Hub {
            info: json!({ "private": false, "default_branch": "main", "permissions": { "admin": true },
                "security_and_analysis": { "secret_scanning": on, "secret_scanning_push_protection": on } }),
            answers: HashMap::new(),
        };
        hub.set("actions/permissions", 200, json!({ "enabled": true, "allowed_actions": "selected", "sha_pinning_required": true }))
            .set("actions/permissions/selected-actions", 200, json!({ "patterns_allowed": ["o/a@*"], "verified_allowed": true }))
            .set("actions/permissions/fork-pr-contributor-approval", 200, json!({ "approval_policy": "all_external_contributors" }))
            .set("actions/permissions/workflow", 200, json!({ "default_workflow_permissions": "read", "can_approve_pull_request_reviews": false }))
            .set("actions/runners?per_page=1", 200, json!({ "total_count": 0 }))
            .workflow(&format!("on: push\npermissions: {{}}\njobs:\n  a:\n    steps:\n      - uses: o/a@{SHA}\n"))
            .set("rules/branches/main?per_page=100", 200, json!([{ "type": "deletion" }, { "type": "non_fast_forward" }, { "type": "pull_request" }, { "type": "required_status_checks" }, { "type": "required_signatures" }]))
            .set("branches/main/protection", 404, json!({ "message": "Branch not protected" }))
            .set("tags?per_page=100", 200, json!([{ "name": "v1" }]))
            .set("rulesets?targets=tag&per_page=100", 200, json!([{ "id": 7, "target": "tag", "enforcement": "active" }]))
            .set("rulesets/7", 200, json!({ "conditions": { "ref_name": { "include": ["refs/tags/v*"], "exclude": [] } }, "rules": [{ "type": "deletion" }, { "type": "update" }] }))
            .set("immutable-releases", 200, json!({ "enabled": true }))
            .set("secret-scanning/alerts?state=open&hide_secret=true&per_page=100", 200, json!([]))
            .set("vulnerability-alerts", 204, Value::Null)
            .set("automated-security-fixes", 200, json!({ "enabled": true, "paused": false }))
            .set("dependabot/alerts?state=open&severity=critical&per_page=100", 200, json!([]))
            .set("code-scanning/analyses?per_page=1", 200, json!([{}]))
            .set("private-vulnerability-reporting", 200, json!({ "enabled": true }))
            .set("keys?per_page=100", 200, json!([{ "read_only": true }]))
            .set("hooks?per_page=100", 200, json!([]))
            .set("collaborators?affiliation=direct&per_page=100", 200, json!([{ "login": "Me", "permissions": { "push": true } }]))
            .set("environments?per_page=100", 200, json!({ "environments": [{ "name": "pages", "protection_rules": [{}] }] }))
    }

    /// A client that asks this, and everything it was asked.
    fn client(self) -> (Client, Arc<Mutex<Vec<Vec<String>>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let gh = Gh::with(move |args| {
            log.lock().unwrap().push(args.iter().map(|a| (*a).to_owned()).collect());
            let path = args.last().unwrap();
            let (status, body) = match path.strip_prefix("repos/me/app") {
                Some("") => (200, self.info.clone()),
                Some(rest) => self.answers.get(rest.trim_start_matches('/')).cloned().unwrap_or((404, json!({ "message": "Not Found" }))),
                None => self.answers.get(*path).cloned().unwrap_or((404, Value::Null)),
            };
            let body = if body.is_null() { String::new() } else { body.to_string() };
            Ok(Ran { code: Some(0), out: format!("HTTP/2.0 {status} X\r\n\r\n{body}"), err: String::new() })
        });
        (Client { gh, zizmor: None }, asked)
    }

    fn audit(self) -> Report {
        self.client().0.audit("me/app").unwrap()
    }
}

fn state(report: &Report, id: &str) -> State {
    report.findings.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("no {id}")).outcome.state
}

fn command<'a>(report: &'a Report, id: &str) -> &'a str {
    &report.findings.iter().find(|f| f.id == id).unwrap().command
}

#[test]
fn a_repository_that_is_set_up_well_is_good() {
    let report = Hub::safe().audit();
    for f in &report.findings {
        let expected = if f.manual { State::Unknown } else { State::Good };
        assert_eq!(f.outcome.state, expected, "{}: {}", f.id, f.outcome.text);
        assert!(f.command.is_empty() && (f.outcome.fix.is_empty() || f.manual), "{}", f.id);
        assert!(f.link.starts_with("https://github.com/me/app/"), "{}", f.link);
    }
    assert_eq!(report.findings.len(), crate::checks::ALL.len(), "every check applies to it");
}

#[test]
fn what_is_wrong_is_told_with_a_way_out() {
    let off = json!({ "status": "disabled" });
    let mut hub = Hub::safe()
        .set("actions/permissions", 200, json!({ "enabled": true, "allowed_actions": "all", "sha_pinning_required": false }))
        .set("actions/permissions/fork-pr-contributor-approval", 200, json!({ "approval_policy": "first_time_contributors" }))
        .set("actions/permissions/workflow", 200, json!({ "default_workflow_permissions": "write", "can_approve_pull_request_reviews": true }))
        .set("actions/runners?per_page=1", 200, json!({ "total_count": 1 }))
        .workflow("on: pull_request_target\njobs:\n  a:\n    steps:\n      - uses: o/a@v1\n      - uses: actions/checkout@v4\n      - uses: me/own@main\n")
        .set("rules/branches/main?per_page=100", 200, json!([]))
        .set("rulesets?targets=tag&per_page=100", 200, json!([]))
        .set("immutable-releases", 200, json!({ "enabled": false }))
        .set("vulnerability-alerts", 404, json!({}))
        .set("automated-security-fixes", 404, json!({}))
        .set("code-scanning/analyses?per_page=1", 404, json!({ "message": "no analysis found" }))
        .set("private-vulnerability-reporting", 200, json!({ "enabled": false }))
        .set("keys?per_page=100", 200, json!([{ "read_only": false, "title": "ci" }]))
        .set("hooks?per_page=100", 200, json!([{ "active": true, "config": { "insecure_ssl": "1", "url": "https://h.example/t0ken" } }]))
        .set("collaborators?affiliation=direct&per_page=100", 200, json!([{ "login": "other", "permissions": { "push": true } }]))
        .set("environments?per_page=100", 200, json!({ "environments": [{ "name": "prod", "protection_rules": [], "deployment_branch_policy": null }] }));
    hub.info["security_and_analysis"] = json!({ "secret_scanning": off, "secret_scanning_push_protection": off });
    let report = hub.audit();

    for id in [
        "actions-allowed",
        "actions-pinned",
        "actions-fork-approval",
        "actions-token",
        "actions-runners",
        "branch-history",
        "code-secret-scanning",
        "code-push-protection",
    ] {
        assert_eq!(state(&report, id), State::Bad, "{id}");
    }
    for id in [
        "actions-approve",
        "actions-files",
        "branch-review",
        "branch-checks",
        "branch-signed",
        "release-tags",
        "release-immutable",
        "code-alerts",
        "code-updates",
        "code-scanning",
        "code-reporting",
        "access-keys",
        "access-hooks",
        "access-collaborators",
        "access-environments",
    ] {
        assert_eq!(state(&report, id), State::Weak, "{id}");
    }
    let allow = command(&report, "actions-allowed");
    assert!(
        allow.contains("-f 'patterns_allowed[]=o/a@v1'") && !allow.contains("actions/checkout") && !allow.contains("me/own"),
        "{allow}"
    );
    assert!(command(&report, "actions-pinned").contains("allowed_actions=all -F sha_pinning_required=true"));
    assert!(command(&report, "branch-history").contains("repos/me/app/rulesets --input -"));
    let text = serde_json::to_string(&report).unwrap();
    assert!(!text.contains("t0ken"), "the address of a webhook may hold a token");
}

#[test]
fn a_name_in_a_workflow_cannot_become_a_command() {
    let report = Hub::safe()
        .set("actions/permissions", 200, json!({ "enabled": true, "allowed_actions": "all" }))
        .workflow("on: push\njobs:\n  a:\n    steps:\n      - uses: o/a@v1';touch${IFS}/tmp/x;'\n")
        .audit();
    assert_eq!(command(&report, "actions-allowed"), "");
}

#[test]
fn a_private_repository_without_some_features_is_never_good_there() {
    let mut hub = Hub::safe()
        .set("actions/permissions/fork-pr-workflows-private-repos", 200, json!({ "run_workflows_from_fork_pull_requests": false }))
        .set("rules/branches/main?per_page=100", 403, json!({ "message": "Upgrade to GitHub Pro to enable this feature." }))
        .set("code-scanning/analyses?per_page=1", 403, json!({ "message": "Code scanning is not enabled" }));
    hub.info["private"] = json!(true);
    hub.info["security_and_analysis"] = Value::Null;
    let report = hub.audit();
    for id in ["branch-history", "branch-review", "code-secret-scanning", "code-push-protection", "code-scanning"] {
        assert_eq!(state(&report, id), State::Unknown, "{id}");
    }
    assert!(report.findings.iter().all(|f| f.id != "code-reporting"));
}

#[test]
fn a_list_of_actions_is_not_suggested_where_github_ignores_it() {
    let mut hub = Hub::safe().set("actions/permissions", 200, json!({ "enabled": true, "allowed_actions": "all" }));
    hub.info["private"] = json!(true);
    assert_eq!(command(&hub.audit(), "actions-allowed"), "");
}

#[test]
fn with_actions_off_nothing_of_them_is_checked() {
    let report = Hub::safe().set("actions/permissions", 200, json!({ "enabled": false })).audit();
    let of_actions: Vec<_> = report.findings.iter().filter(|f| f.area == "actions").map(|f| f.id).collect();
    assert_eq!(of_actions, ["actions-allowed"]);
}

#[test]
fn zizmor_decides_how_bad_the_workflows_are() {
    use crate::workflows::Severity;
    for (severity, expected) in [(Severity::High, State::Bad), (Severity::Medium, State::Weak), (Severity::Note, State::Good)] {
        let (mut client, _) = Hub::safe().client();
        client.zizmor = Some(Box::new(move |files| {
            assert_eq!(files[0].path, ".github/workflows/ci.yml");
            Ok(vec![Flaw { severity, rule: "r".into(), text: "t".into(), file: files[0].path.clone(), line: 2 }])
        }));
        let report = client.audit("me/app").unwrap();
        assert_eq!(state(&report, "actions-files"), expected);
        if expected != State::Good {
            assert_eq!(command(&report, "actions-files"), "GH_TOKEN=$(gh auth token) zizmor --no-config me/app");
        }
    }
}

#[test]
fn a_tag_that_is_moved_on_purpose_stays_free() {
    let tags = json!([{ "name": "v1" }, { "name": "v1.2.0" }]);
    let report = Hub::safe().set("tags?per_page=100", 200, tags.clone()).set("rulesets?targets=tag&per_page=100", 200, json!([])).audit();
    assert!(command(&report, "release-tags").contains(r#""include":["refs/tags/v*.*"]"#));

    let kept = json!({ "conditions": { "ref_name": { "include": ["refs/tags/v*.*"], "exclude": [] } }, "rules": [{ "type": "deletion" }, { "type": "update" }] });
    let report = Hub::safe().set("tags?per_page=100", 200, tags).set("rulesets/7", 200, kept.clone()).audit();
    assert_eq!(state(&report, "release-tags"), State::Good);
    // Without such a tag, every version tag has to be covered.
    let report = Hub::safe().set("tags?per_page=100", 200, json!([{ "name": "v7.1" }])).set("rulesets/7", 200, kept).audit();
    assert_eq!(state(&report, "release-tags"), State::Weak);
}

#[test]
fn an_action_of_the_repository_itself_is_followed() {
    let report = Hub::safe()
        .workflow("on: push\npermissions: {}\njobs:\n  a:\n    steps:\n      - uses: ./.github/actions/setup\n")
        .set("contents/.github/actions/setup", 200, json!([{ "name": "action.yml", "type": "file" }]))
        .file(".github/actions/setup/action.yml", "runs:\n  steps:\n    - uses: o/a@v1\n")
        .audit();
    assert_eq!(state(&report, "actions-files"), State::Weak);
}

#[test]
fn only_questions_that_change_nothing_are_asked() {
    let (client, asked) = Hub::safe().client();
    client.audit("me/app").unwrap();
    let _ = client.repositories();
    let asked = asked.lock().unwrap();
    assert!(asked.len() > 20 && asked.len() <= crate::QUESTIONS + 1, "{}", asked.len());
    for args in asked.iter() {
        assert_eq!(args[..6], ["api", "--method", "GET", "--hostname", "github.com", "--include"], "{args:?}");
        assert_eq!(args.len(), 7, "{args:?}");
    }
    let mut paths: Vec<_> = asked.iter().map(|a| &a[6]).collect();
    paths.sort();
    let all = paths.len();
    paths.dedup();
    assert_eq!(paths.len(), all, "nothing is asked twice");
}

#[test]
fn what_cannot_be_checked_at_all_says_so() {
    let (client, asked) = Hub::safe().client();
    assert_eq!(client.audit("../app").err(), Some(Problem::Name));
    assert!(asked.lock().unwrap().is_empty());

    let mut hub = Hub::safe();
    hub.info["permissions"]["admin"] = json!(false);
    assert_eq!(hub.client().0.audit("me/app").err(), Some(Problem::NotAdmin));

    let limited = Hub::safe().set("keys?per_page=100", 403, json!({ "message": "API rate limit exceeded" }));
    assert_eq!(limited.client().0.audit("me/app").err(), Some(Problem::RateLimited));
}

#[test]
fn the_owned_repositories_are_listed_page_by_page() {
    let one = |n: usize| json!({ "full_name": format!("me/r{n}"), "private": n == 0, "pushed_at": "2026-12-24T10:00:00Z" });
    let page = |p| format!("user/repos?affiliation=owner&sort=pushed&per_page=100&page={p}");
    let mut hub = Hub::safe();
    hub.answers.insert(page(1), (200, Value::Array((0..100).map(one).collect())));
    hub.answers.insert(page(2), (200, json!([one(100), { "full_name": "bad name" }])));
    let all = hub.client().0.repositories().unwrap();
    assert_eq!((all.len(), all[0].private, all[100].name.as_str()), (101, true, "me/r100"));
}

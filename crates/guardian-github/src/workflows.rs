//! The workflows and actions of a repository: fetched, read, and given to `zizmor` if the person has it. They are text
//! that anyone who can push may have written, so nothing in them is run, and little of it is passed on.

use crate::{
    Problem, program,
    repo::{Repo, encoded},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{collections::BTreeSet, fs, io, path::PathBuf, time::Duration};

/// A file of the repository, with its path in it.
pub struct File {
    pub path: String,
    pub text: String,
}

pub(crate) struct Workflows {
    pub files: Vec<File>,
    /// Files that are there but could not be read, so nothing is known about them.
    pub unread: usize,
}

impl Workflows {
    /// The workflows and actions, without settings files such as the one of Dependabot.
    pub fn runnable(&self) -> impl Iterator<Item = &File> {
        self.files.iter().filter(|f| !f.path.starts_with(".github/dependabot."))
    }
}

/// An action or workflow that a file uses, `action@reference`.
#[derive(Debug, PartialEq, Eq)]
pub struct Use {
    pub action: String,
    pub reference: String,
    pub line: usize,
}

impl Use {
    /// By the full hash of a commit, which nobody can move.
    pub fn pinned(&self) -> bool {
        matches!(self.reference.len(), 40 | 64) && self.reference.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// Whether it can go into a command that a person runs.
    pub fn plain(&self) -> bool {
        let of = |text: &str, more: &[u8]| !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || more.contains(&b));
        of(&self.action, b"-_./") && of(&self.reference, b"-_./+") && self.action.contains('/') && !self.action.starts_with('-')
    }
}

/// What the basic look at one file finds. Lines are counted from 1.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub uses: Vec<Use>,
    /// Folders and files of the repository itself that it uses.
    pub local: Vec<String>,
    /// Container images that a step or an action runs, `docker://…`, with their lines.
    pub images: Vec<(usize, String)>,
    /// Where it runs for pull requests of others with the rights of the repository.
    pub pull_request_target: Vec<usize>,
    pub write_all: Vec<usize>,
    /// Whether it says anywhere what its token may do.
    pub permissions: bool,
}

/// Reads line by line. It does not know YAML, so it misses what is written in unusual ways, which `zizmor` does not.
pub fn read_workflow(text: &str) -> Seen {
    let mut seen = Seen::default();
    for (at, line) in text.lines().enumerate() {
        let at = at + 1;
        let line = line.split_once(" #").map_or(line, |(before, _)| before).trim();
        if line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("- ").unwrap_or(line).trim();
        if line.starts_with("pull_request_target") || (line.starts_with("on:") && line.contains("pull_request_target")) {
            seen.pull_request_target.push(at);
        }
        if let Some(value) = line.strip_prefix("permissions:") {
            seen.permissions = true;
            if value.trim().trim_matches(['"', '\'']) == "write-all" {
                seen.write_all.push(at);
            }
        }
        // An action that is a container image names it here.
        if let Some(value) = line.strip_prefix("image:") {
            seen.images.extend(value.trim().trim_matches(['"', '\'']).strip_prefix("docker://").map(|i| (at, i.to_owned())));
        }
        let Some(value) = line.strip_prefix("uses:") else { continue };
        let value = value.trim().trim_matches(['"', '\'']);
        if let Some(local) = value.strip_prefix("./").or_else(|| value.strip_prefix("$/")) {
            seen.local.push(local.trim_end_matches('/').to_owned());
        } else if let Some(image) = value.strip_prefix("docker://") {
            seen.images.push((at, image.to_owned()));
        } else if let Some((action, reference)) = value.split_once('@') {
            seen.uses.push(Use { action: action.to_owned(), reference: reference.to_owned(), line: at });
        }
    }
    seen
}

/// Something `zizmor` found. The order is how bad it is, the worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    High,
    Medium,
    Low,
    Note,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Flaw {
    pub severity: Severity,
    pub rule: String,
    pub text: String,
    pub file: String,
    pub line: u64,
}

/// The `json-v1` output of `zizmor`. `None` if it is something else.
pub fn read_zizmor(text: &str) -> Option<Vec<Flaw>> {
    let all: Vec<Value> = serde_json::from_str(text).ok()?;
    let mut flaws: Vec<Flaw> = all
        .iter()
        .filter(|f| f["ignored"] != true)
        .map(|f| {
            let places = f["locations"].as_array().map_or(&[][..], Vec::as_slice);
            let place = places.iter().find(|p| p["symbolic"]["kind"] == "Primary").or(places.first()).unwrap_or(&Value::Null);
            let key = &place["symbolic"]["key"]["Local"];
            let file = key["verbatim_path"].as_str().or_else(|| key["given_path"].as_str()).unwrap_or_default();
            Flaw {
                severity: match f["determinations"]["severity"].as_str() {
                    Some("High") => Severity::High,
                    Some("Medium") => Severity::Medium,
                    Some("Low") => Severity::Low,
                    _ => Severity::Note,
                },
                rule: crate::shown(f["ident"].as_str().unwrap_or("unnamed")),
                text: crate::shown(f["desc"].as_str().unwrap_or_default()),
                file: crate::shown(file.trim_start_matches("./")),
                line: place["concrete"]["location"]["start_point"]["row"].as_u64().map_or(0, |row| row.saturating_add(1)),
            }
        })
        .collect();
    flaws.sort_by(|a, b| (a.severity, &a.file, a.line).cmp(&(b.severity, &b.file, b.line)));
    Some(flaws)
}

pub(crate) type Scan = dyn Fn(&[File]) -> io::Result<Vec<Flaw>> + Send + Sync;

/// Runs `zizmor` on copies of the files, without network and without any settings of the repository that could hide
/// what it finds. So it never gets the sign-in of the person.
pub(crate) fn zizmor(program: PathBuf) -> Box<Scan> {
    Box::new(move |files| {
        let folder = tempfile::tempdir()?;
        let mut args = vec!["--offline".to_owned(), "--no-config".into(), "--format=json-v1".into()];
        for file in files {
            let path = folder.path().join(&file.path);
            fs::create_dir_all(path.parent().ok_or_else(|| io::Error::other("a file without a folder"))?)?;
            fs::write(path, &file.text)?;
            args.push(format!("./{}", file.path));
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let env = [("HOME", folder.path().as_os_str()), ("NO_COLOR", "1".as_ref())];
        let ran = program::run(&program, &args, &env, Some(folder.path()), Duration::from_secs(60))?;
        // 11 to 14 tell how bad the worst finding is.
        match ran.code {
            Some(0 | 11..=14) => read_zizmor(&ran.out).ok_or_else(|| io::Error::other("it gave an answer that is not known")),
            _ => Err(io::Error::other(crate::shown(ran.err.lines().last().unwrap_or("it failed")))),
        }
    })
}

/// More is not looked at, and counts as not read.
const MOST_FILES: usize = 60;
const LARGEST: u64 = 512 * 1024;

/// One part of a path, which can be a file name on this Mac too.
fn plain(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 200
        && !name.starts_with('-')
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

fn address(path: &str) -> String {
    if path.is_empty() { "contents".into() } else { format!("contents/{}", path.split('/').map(encoded).collect::<Vec<_>>().join("/")) }
}

/// The names in a folder of the repository, and whether each is a file. Nothing if there is no such folder.
fn list(repo: &Repo, folder: &str) -> Result<Vec<(String, bool)>, Problem> {
    let listed = repo.read(&address(folder))?.unwrap_or_default();
    Ok(listed.as_array().into_iter().flatten().filter_map(|e| Some((e["name"].as_str()?.to_owned(), e["type"] == "file"))).collect())
}

fn yaml(name: &str) -> bool {
    name.ends_with(".yml") || name.ends_with(".yaml")
}

pub(crate) fn fetch(repo: &Repo) -> Result<Workflows, Problem> {
    let mut wanted = Vec::new();
    let mut unread = 0;
    let root = list(repo, "")?;
    wanted.extend(root.iter().filter(|(n, file)| *file && (n == "action.yml" || n == "action.yaml")).map(|(n, _)| n.clone()));
    if root.iter().any(|(n, file)| !file && n == ".github") {
        let inside = list(repo, ".github")?;
        wanted.extend(
            inside
                .iter()
                .filter(|(n, file)| *file && (n == "dependabot.yml" || n == "dependabot.yaml"))
                .map(|(n, _)| format!(".github/{n}")),
        );
        if inside.iter().any(|(n, file)| !file && n == "workflows") {
            for (name, file) in list(repo, ".github/workflows")? {
                if !file || !yaml(&name) {
                    continue;
                }
                if plain(&name) {
                    wanted.push(format!(".github/workflows/{name}"));
                } else {
                    unread += 1;
                }
            }
        }
    }

    let mut files: Vec<File> = Vec::new();
    let mut known: BTreeSet<String> = wanted.iter().cloned().collect();
    let mut at = 0;
    while at < wanted.len() {
        let path = wanted[at].clone();
        at += 1;
        if files.len() == MOST_FILES {
            unread += wanted.len() + 1 - at;
            break;
        }
        let Some(text) = text(repo, &path)? else {
            unread += 1;
            continue;
        };
        // An action of the repository itself uses others, which count as much.
        for local in read_workflow(&text).local {
            if yaml(&local) || !local.split('/').all(|p| p.is_empty() || plain(p)) {
                continue;
            }
            let inside = list(repo, &local)?;
            if let Some((name, _)) = inside.iter().find(|(n, file)| *file && (n == "action.yml" || n == "action.yaml")) {
                let found = if local.is_empty() { name.clone() } else { format!("{local}/{name}") };
                if known.insert(found.clone()) {
                    wanted.push(found);
                }
            }
        }
        files.push(File { path, text });
    }
    Ok(Workflows { files, unread })
}

/// `None` if it is too large, or not a file with text.
fn text(repo: &Repo, path: &str) -> Result<Option<String>, Problem> {
    let file = repo.need(&address(path))?;
    if file["size"].as_u64().is_none_or(|size| size > LARGEST) || file["encoding"] != "base64" {
        return Ok(None);
    }
    let packed: String = file["content"].as_str().unwrap_or_default().split_whitespace().collect();
    Ok(STANDARD.decode(packed).ok().and_then(|bytes| String::from_utf8(bytes).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "3d3c42e5aac5ba805825da76410c181273ba90b1";

    #[test]
    fn a_workflow_is_read() {
        let seen = read_workflow(&format!(
            "on: [push, pull_request_target]\npermissions: write-all\njobs:\n  a:\n    steps:\n      - uses: actions/checkout@{SHA} # v7\n      - uses: 'me/x/y@v1'\n      # - uses: no/thing@v1\n      - uses: ./.github/actions/setup/\n      - uses: docker://alpine:3\n    uses: o/r/.github/workflows/a.yml@main\n"
        ));
        assert_eq!(
            seen.uses.iter().map(|u| (u.action.as_str(), u.pinned(), u.line)).collect::<Vec<_>>(),
            [("actions/checkout", true, 6), ("me/x/y", false, 7), ("o/r/.github/workflows/a.yml", false, 11),]
        );
        assert_eq!(seen.local, [".github/actions/setup"]);
        assert_eq!((seen.pull_request_target, seen.write_all, seen.permissions), (vec![1], vec![2], true));
        assert_eq!(read_workflow("on: push\n"), Seen::default());
    }

    #[test]
    fn only_harmless_names_go_into_a_command() {
        let of = |action: &str, reference: &str| Use { action: action.into(), reference: reference.into(), line: 1 }.plain();
        assert!(of("a/b", "v1.2+x") && of("a-b/c_d/e.f", "release/v1"));
        for (action, reference) in [("a/b", "v1';rm -rf ~;'"), ("a/$(id)", "v1"), ("a", "v1"), ("-a/b", "v1"), ("a/b", ""), ("a/b`", "1")] {
            assert!(!of(action, reference), "{action}@{reference}");
        }
    }

    #[test]
    fn what_zizmor_tells_is_understood() {
        let one = |severity: &str, ignored: bool| {
            serde_json::json!({ "ident": "x", "desc": "d\u{1b}[31m", "determinations": { "severity": severity }, "ignored": ignored,
                "locations": [{ "symbolic": { "kind": "Related" } }, { "symbolic": { "kind": "Primary", "key": { "Local": { "verbatim_path": "./a.yml" } } }, "concrete": { "location": { "start_point": { "row": 4 } } } }] })
        };
        let flaws = read_zizmor(&serde_json::json!([one("Low", false), one("High", false), one("High", true)]).to_string()).unwrap();
        assert_eq!(flaws.iter().map(|f| f.severity).collect::<Vec<_>>(), [Severity::High, Severity::Low]);
        assert_eq!((flaws[0].file.as_str(), flaws[0].line, flaws[0].text.as_str()), ("a.yml", 5, "d[31m"));
        assert_eq!(read_zizmor("{}"), None);
    }

    #[test]
    fn only_plain_names_are_written_to_disk() {
        assert!(plain("ci.yml") && plain("my flow.yaml") && plain(".hidden.yml"));
        for bad in ["..", "", "a/b", "-x.yml", "a\nb", "a\\b"] {
            assert!(!plain(bad), "{bad}");
        }
        assert_eq!(address(".github/workflows/a b?.yml"), "contents/.github/workflows/a%20b%3F.yml");
    }
}

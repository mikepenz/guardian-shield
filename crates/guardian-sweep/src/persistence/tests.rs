use super::*;
use std::{fs, os::unix::fs::symlink};

/// A Mac in a folder: `home` with one project, and `system` for `/`.
struct Mac {
    folder: tempfile::TempDir,
    processes: Vec<String>,
}

impl Mac {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("home/code/app")).unwrap();
        Self { folder, processes: Vec::new() }
    }

    fn root(&self) -> PathBuf {
        fs::canonicalize(self.folder.path()).unwrap()
    }

    fn write(&self, path: &str, body: impl AsRef<[u8]>) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn found(&self, indicators: &'static [Indicator]) -> Vec<Trace> {
        let root = self.root();
        let processes = self.processes.iter().zip(100..).map(|(c, pid)| Process { pid, command: c.clone() }).collect();
        let places = Places { home: root.join("home"), system: root.join("system"), processes };
        let projects = BTreeSet::from([root.join("home/code/app")]);
        let sites = BTreeSet::from([root.join("home/site-packages")]);
        let at = Where { projects: &projects, sites: &sites };
        traces_of(indicators, &places, &at, &mut BTreeSet::new(), &AtomicBool::new(false))
    }

    /// `id what sure place`, with the place below the fixture.
    fn traces(&self) -> Vec<String> {
        let root = text(&self.root()) + "/";
        let found = self.found(&ALL);
        found
            .iter()
            .map(|t| format!("{} {} {} {}", t.id, t.what, if t.sure { "sure" } else { "name" }, t.place.replace(&root, "")))
            .collect()
    }
}

fn plist(label: &str) -> String {
    format!("<?xml version=\"1.0\"?>\n<plist><dict>\n<key>Label</key>\n<string>{label}</string>\n</dict></plist>\n")
}

fn below(at: &At) -> String {
    match at {
        At::Home(p) => format!("home/{p}"),
        At::Project(p) => format!("home/code/app/{p}"),
        At::Site(p) => format!("home/site-packages/{p}"),
        At::System(p) => format!("system/{p}"),
    }
}

/// One inert fixture for each entry of the shipped file, made from the entry.
#[test]
fn each_entry_is_found_and_says_no_more_than_it_knows() {
    for indicator in ALL.iter() {
        for m in &indicator.matches {
            let mut mac = Mac::new();
            // What the entry's checksum stands for cannot be made up, so only the name is there.
            let body = m.contains.join("\n") + "\nan inert fixture\n";
            let sure = match &m.what {
                What::Nothing => unreachable!(),
                What::File(at) => {
                    mac.write(&below(at), &body);
                    !m.contains.is_empty()
                }
                What::Folder(at) => {
                    fs::create_dir_all(mac.root().join(below(at))).unwrap();
                    false
                }
                What::Label(label) => {
                    mac.write("home/Library/LaunchAgents/any-name.plist", plist(label));
                    true
                }
                What::Process(words) => {
                    mac.processes.push(format!("/bin/sh {}", words.join(" ")));
                    false
                }
            };
            let found = mac.found(&ALL);
            let own: Vec<_> = found.iter().filter(|t| t.id == indicator.id).collect();
            if m.only_if_content && m.contains.is_empty() {
                assert!(own.is_empty(), "{m:?}: {own:?}");
            } else {
                assert_eq!(own.iter().map(|t| t.sure).collect::<Vec<_>>(), [sure], "{m:?}: {found:?}");
            }
        }
    }
}

#[test]
fn look_alikes_are_not_sure() {
    let mac = Mac::new();
    // Of a browser's updater, and of a terminal that keeps its files where the backdoor put its own.
    mac.write("home/Library/LaunchAgents/com.google.keystone.agent.plist", plist("com.google.keystone.agent"));
    mac.write("home/Library/LaunchAgents/other.plist", plist("com.user.gh-token-monitor-of-my-own"));
    mac.write("home/.local/share/kitty/sessions.conf", "cat.py");
    // A project's own files of these names.
    mac.write("home/code/app/.claude/settings.json", "{}");
    mac.write("home/code/app/.vscode/tasks.json", "{}");
    mac.write("home/code/app/.github/workflows/codeql_analysis.yml", "name: CodeQL");
    mac.write("home/code/app/.github/workflows/discussion.yaml", "name: Discussion Create\non: discussion");
    mac.write("home/site-packages/litellm/__init__.py", "");
    assert_eq!(mac.traces(), Vec::<String>::new());
    // A name that malware used, on something of one's own.
    let mut mac = mac;
    mac.write("home/code/app/.vscode/setup.mjs", "console.log('my own')");
    mac.write("home/Library/LaunchAgents/com.user.kitty-monitor.plist", plist("com.user.kitty-monitor"));
    mac.processes.push("vim /Users/x/.local/bin/gh-token-monitor.sh".into());
    assert_eq!(
        mac.traces(),
        [
            "nx-console-backdoor file name home/Library/LaunchAgents/com.user.kitty-monitor.plist",
            "shai-hulud-project-files file name home/code/app/.vscode/setup.mjs",
            "shai-hulud-token-monitor running process name 100",
        ]
    );
}

#[test]
fn a_checksum_or_the_content_makes_it_sure() {
    // Of the three bytes `abc`.
    let data = r#"
[[indicator]]
id = "test"
name = "Test"
seen = "never"
steals = "nothing"
sources = ["https://example.com"]
[[indicator.match]]
path = "~/hashed"
sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
only_if_content = true
[[indicator.match]]
path = "~/held"
contains = [
    "one text",
    "and another",
]
"#;
    let data: &'static [Indicator] = data::parse(data).unwrap().leak();
    let mac = Mac::new();
    mac.write("home/hashed", "abd");
    mac.write("home/held", "one text");
    let sure = |mac: &Mac| mac.found(data).iter().map(|t| t.sure).collect::<Vec<_>>();
    assert_eq!(sure(&mac), [false]);
    mac.write("home/hashed", "abc");
    mac.write("home/held", "one text and another");
    assert_eq!(sure(&mac), [true, true]);
    // A link is not read: where it leads is not what is at this place.
    let root = mac.root();
    fs::rename(root.join("home/hashed"), root.join("home/elsewhere")).unwrap();
    symlink(root.join("home/elsewhere"), root.join("home/hashed")).unwrap();
    assert_eq!(sure(&mac), [true]);
}

#[test]
fn labels_are_read_from_both_forms() {
    let binary = |label: &str| [b"bplist00\xd1\x01\x02ULabel".as_slice(), &[0x5f, 0x10, label.len() as u8], label.as_bytes()].concat();
    assert!(labelled(&binary("com.user.gh-token-monitor"), "com.user.gh-token-monitor"));
    assert!(!labelled(&binary("com.user.gh-token-monitor-too"), "com.user.gh-token-monitor"));
    assert!(labelled(plist("a.b").as_bytes(), "a.b"));
    assert!(!labelled(plist("a.bc").as_bytes(), "a.b"));
    assert!(!labelled(b"<string>a.b</string>", "a.b"));
}

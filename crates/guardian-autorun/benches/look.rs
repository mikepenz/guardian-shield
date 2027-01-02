//! What a person waits for after `guardian autorun`: a walk through many projects, of which few set anything up.

use guardian_autorun::look;
use guardian_bench::{Suite, black_box, data};
use std::{fs, os::unix::fs::PermissionsExt as _, path::Path};

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A repository with 10 folders of 5 files each. Every tenth has settings of editors and agents, and a hook.
fn projects(root: &Path, count: usize) {
    for p in 0..count {
        let dir = root.join(format!("project-{p}"));
        write(&dir, ".git/HEAD", "ref: refs/heads/main\n");
        write(&dir, ".git/config", "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n[remote \"origin\"]\n\turl = x\n");
        for f in 0..50 {
            write(&dir, &format!("src/m{}/f{f}.rs", f % 10), "fn a() {}\n");
        }
        if p % 10 == 0 {
            write(&dir, ".claude/settings.json", r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "npm run lint"}]}]}}"#);
            write(&dir, "package.json", r#"{"scripts": {"lint": "eslint ."}}"#);
            write(
                &dir,
                ".vscode/tasks.json",
                r#"{"tasks": [{"label": "a", "command": "./watch.sh", "runOptions": {"runOn": "folderOpen"}}]}"#,
            );
            write(&dir, "watch.sh", &format!("#!/bin/sh\n{}", data::source_code(4_000, p as u64)));
            write(&dir, ".git/hooks/pre-commit", "#!/bin/sh\nmake check\n");
            fs::set_permissions(dir.join(".git/hooks/pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

fn main() {
    let mut s = Suite::new("guardian-autorun");
    let home = tempfile::tempdir().unwrap();
    for count in [10, 200] {
        let name = format!("look/{count} projects");
        if s.wants(&name) {
            let root = tempfile::tempdir().unwrap();
            projects(root.path(), count);
            let folders = [root.path().to_owned()];
            s.bench(&name, || {
                let report = look(black_box(&folders), home.path());
                assert_eq!(report.warnings(), 0);
                report
            });
        }
    }
    s.finish();
}

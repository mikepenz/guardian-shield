//! The check before commits with a real `git`, in folders made for each test. The settings of the person are never read:
//! `HOME` and `GIT_CONFIG_GLOBAL` lead into the test folder, and a stand-in answers for the service.

use guardian_setup::git_hook::{self, Extras, Places};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
};

/// A published example with a right checksum, built from parts. It was never a real token.
fn token() -> String {
    format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17")
}

const PLAIN: Extras = Extras { strict: false, named: false };
const STRICT: Extras = Extras { strict: true, named: false };

struct Lab {
    dir: tempfile::TempDir,
    asked: Arc<Mutex<Vec<Value>>>,
}

struct Done {
    ok: bool,
    said: String,
}

impl Lab {
    /// `None` where Git is too old to run such hooks.
    fn new(extras: Extras) -> Option<Self> {
        let version = String::from_utf8(Command::new("git").arg("--version").output().ok()?.stdout).ok()?;
        let mut numbers = version.split(['.', ' ']).filter_map(|n| n.parse::<u32>().ok());
        if (numbers.next()?, numbers.next()?) < (2, 54) {
            eprintln!("skipped: {version} does not run hooks from its settings");
            return None;
        }
        let lab = Self { dir: tempfile::tempdir().unwrap(), asked: Arc::default() };
        let (home, folder) = (lab.path("home"), lab.path("folder"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::write(home.join(".gitconfig"), "[user]\n\tname = t\n\temail = t@example.invalid\n[init]\n\tdefaultBranch = main\n").unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_guardian"), folder.join("bin/guardian")).unwrap();
        lab.publish(&[]);
        lab.serve();
        git_hook::add(&Places { home, ..Places::default() }, &folder, extras).unwrap();
        lab.sh("", &["init", "-q", "repo"]);
        lab.write("repo/a", "one\n");
        lab.commit("repo", "first");
        Some(lab)
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(rest)
    }

    fn publish(&self, allowed: &[&str]) {
        fs::write(self.path("folder/commits.json"), json!({ "salt": "5".repeat(64), "allowed": allowed }).to_string()).unwrap();
    }

    /// Answers like the service and keeps what it was told.
    fn serve(&self) {
        let listener = UnixListener::bind(self.path("folder/control.sock")).unwrap();
        let asked = self.asked.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut line = String::new();
                // Some only look whether anyone is there.
                if BufReader::new(&stream).read_line(&mut line).is_ok() && !line.is_empty() {
                    asked.lock().unwrap().push(serde_json::from_str(&line).unwrap());
                    let _ = stream.write_all(b"{\"ok\":true}\n");
                }
            }
        });
    }

    fn run(&self, dir: &str, program: &str, args: &[&str]) -> Done {
        let mut command = Command::new(program);
        command.args(args).current_dir(self.path(dir)).env_clear();
        command
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.path("home"))
            .env("GIT_CONFIG_GLOBAL", self.path("home/.gitconfig"));
        command.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_EDITOR", "true").env("GUARDIAN_FOLDER", self.path("folder"));
        // A run that measures coverage says here where programs write what they ran. Without it they write into the
        // test's own repository.
        if let Some(to) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", to);
        }
        let out = command.output().unwrap();
        Done { ok: out.status.success(), said: String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr) }
    }

    fn git(&self, dir: &str, args: &[&str]) -> Done {
        self.run(dir, "git", args)
    }

    /// For steps that have to work and say nothing about us.
    fn sh(&self, dir: &str, args: &[&str]) -> String {
        let done = self.git(dir, args);
        assert!(done.ok && !done.said.contains("Guardian"), "git {args:?}: {}", done.said);
        done.said
    }

    fn write(&self, file: &str, text: &str) {
        fs::create_dir_all(self.path(file).parent().unwrap()).unwrap();
        fs::write(self.path(file), text).unwrap();
    }

    fn commit(&self, dir: &str, message: &str) {
        self.sh(dir, &["add", "-A"]);
        self.sh(dir, &["commit", "-q", "-m", message]);
    }

    /// Puts a secret into the history, as before the check was there.
    fn commit_unchecked(&self, dir: &str, file: &str, message: &str) {
        self.write(&format!("{dir}/{file}"), &format!("key = {}\n", token()));
        self.sh(dir, &["add", "-A"]);
        self.sh(
            dir,
            &["-c", "hook.guardian-shield.enabled=false", "-c", "hook.guardian-shield-strict.enabled=false", "commit", "-q", "-m", message],
        );
    }

    fn head(&self, dir: &str) -> String {
        self.sh(dir, &["rev-parse", "HEAD"])
    }

    fn told(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

/// Stopped, told where and what, and never the secret.
fn stopped(done: &Done, at: &str) {
    assert!(!done.ok && done.said.contains("stopped this commit") && done.said.contains(at), "{}", done.said);
    assert!(!done.said.contains(&token()[4..30]), "{}", done.said);
}

#[test]
fn stops_a_secret_and_lets_the_rest_through() {
    let Some(lab) = Lab::new(PLAIN) else { return };
    let hook = lab.path("repo/.git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\necho ran >> \"$PWD/.git/own-hook\"\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    lab.write("repo/config/dev settings.toml", &format!("a = 1\n\ntoken = \"{}\"\n", token()));
    lab.sh("repo", &["add", "-A"]);
    let done = lab.git("repo", &["commit", "-q", "-m", "x"]);
    stopped(&done, "config/dev settings.toml:3  GitHub token  ghp_…Lq17");
    assert!(lab.path("repo/.git/own-hook").exists(), "the hook of the repository still runs");

    let told = lab.told();
    assert_eq!((told.len(), told[0]["command"].as_str()), (1, Some("commit-stopped")));
    assert_eq!(told[0]["repository"], lab.path("repo").to_str().unwrap());
    let finding = &told[0]["findings"][0];
    assert!(!told[0].to_string().contains(&token()[4..30]));
    assert!(done.said.contains(&finding["id"].as_str().unwrap()[..12]));

    // What the person lets through passes, in this file only, then everywhere.
    lab.publish(&[finding["id"].as_str().unwrap()]);
    lab.sh("repo", &["commit", "-q", "-m", "allowed"]);
    lab.write("repo/other", &token());
    lab.sh("repo", &["add", "-A"]);
    stopped(&lab.git("repo", &["commit", "-q", "-m", "x"]), "other:1");
    lab.publish(&[finding["anywhere"].as_str().unwrap()]);
    lab.sh("repo", &["commit", "-q", "-m", "allowed everywhere"]);

    let asked =
        lab.run("repo", lab.path("folder/bin/guardian").to_str().unwrap(), &["commit-check", "ask", "0123456789ab", "a test", "value"]);
    assert!(asked.ok && asked.said.contains("not allowed yet"), "{}", asked.said);
    assert_eq!(lab.told().last().unwrap(), &json!({ "command": "ask-commit", "id": "0123456789ab", "reason": "a test value" }));

    // Removing Guardian Shield takes the lines out again.
    let undone = lab.run("repo", lab.path("folder/bin/guardian").to_str().unwrap(), &["setup", "--undo"]);
    assert!(undone.ok, "{}", undone.said);
    assert_eq!(
        fs::read_to_string(lab.path("home/.gitconfig")).unwrap(),
        "[user]\n\tname = t\n\temail = t@example.invalid\n[init]\n\tdefaultBranch = main\n"
    );
}

#[test]
fn warnings_and_what_is_already_there_do_not_stop() {
    let Some(lab) = Lab::new(PLAIN) else { return };
    lab.write("repo/.env", "NAME=value\n");
    lab.write("repo/map.js", &format!("const k = \"{}{}\";\n", concat!("AI", "za"), "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw"));
    lab.sh("repo", &["add", "-f", "-A"]);
    let done = lab.git("repo", &["commit", "-q", "-m", "x"]);
    assert!(
        done.ok
            && done.said.contains("look at these")
            && done.said.contains(".env  .env file")
            && done.said.contains("map.js:1  Google API key"),
        "{}",
        done.said
    );

    // A line next to a secret that is there already, and moving its file, add nothing.
    lab.commit_unchecked("repo", "kept", "old");
    lab.write("repo/kept", &format!("key = {}\n# more\n", token()));
    lab.commit("repo", "edit");
    lab.sh("repo", &["mv", "kept", "moved"]);
    lab.commit("repo", "move");
    lab.sh("repo", &["rm", "-q", "moved"]);
    lab.commit("repo", "remove");
}

#[test]
fn never_locks_a_person_out() {
    let Some(lab) = Lab::new(STRICT) else { return };
    let change = |n: u32| {
        lab.write("repo/s", &format!("{n}\n{}\n", token()));
        lab.sh("repo", &["add", "-A"]);
        lab.git("repo", &["commit", "-q", "-m", "x"])
    };
    // The service is down.
    fs::remove_file(lab.path("folder/control.sock")).unwrap();
    let done = change(1);
    assert!(done.ok && done.said.contains("cannot reach its service") && done.said.contains("s:2  GitHub token"), "{}", done.said);
    lab.sh("repo", &["reset", "-q", "--hard", "HEAD~"]);
    lab.serve();
    // The program crashes, then is gone.
    let guardian = lab.path("folder/bin/guardian");
    fs::remove_file(&guardian).unwrap();
    fs::write(&guardian, "#!/bin/sh\nexit 101\n").unwrap();
    fs::set_permissions(&guardian, fs::Permissions::from_mode(0o755)).unwrap();
    let done = change(2);
    assert!(done.ok && done.said.contains("could not check"), "{}", done.said);
    fs::remove_file(&guardian).unwrap();
    let done = change(3);
    assert!(done.ok && done.said.contains("is missing"), "{}", done.said);
}

#[test]
fn the_stricter_check_catches_commits_that_skip_hooks() {
    let Some(lab) = Lab::new(STRICT) else { return };
    let before = lab.head("repo");
    lab.write("repo/s", &token());
    lab.sh("repo", &["add", "-A"]);
    stopped(&lab.git("repo", &["commit", "--no-verify", "-q", "-m", "x"]), "s:1");
    stopped(&lab.git("repo", &["commit", "-q", "-m", "x"]), "s:1");
    assert_eq!(lab.head("repo"), before);
    assert_eq!(lab.sh("repo", &["status", "--porcelain"]), "A  s\n", "what was staged stays staged");
    // Also on no branch.
    lab.sh("repo", &["reset", "-q", "--hard"]);
    lab.sh("repo", &["checkout", "-q", "--detach"]);
    lab.write("repo/s", &token());
    lab.sh("repo", &["add", "-A"]);
    assert!(!lab.git("repo", &["commit", "--no-verify", "-q", "-m", "x"]).ok);
}

/// Git moves branches for many things besides new commits, with secrets that are in the history already.
#[test]
fn the_stricter_check_blocks_nothing_else() {
    let Some(lab) = Lab::new(STRICT) else { return };
    lab.sh("", &["clone", "-q", "repo", "other"]);
    lab.commit_unchecked("repo", "secret", "has a secret");
    lab.write("repo/b", "two\n");
    lab.commit("repo", "after");

    // Bring it to another repository in every way.
    lab.sh("", &["clone", "-q", "repo", "clone"]);
    lab.sh("", &["clone", "-q", "--no-local", "--depth=1", "repo", "shallow"]);
    lab.sh("other", &["fetch", "-q"]);
    lab.sh("other", &["fetch", "-q", "../repo", "main:side"]);
    lab.sh("other", &["pull", "-q", "--ff-only"]);
    lab.sh("other", &["reset", "-q", "--hard", "HEAD~2"]);
    lab.write("other/mine", "mine\n");
    lab.commit("other", "mine");
    lab.sh("other", &["pull", "-q", "--rebase"]);
    lab.sh("other", &["reset", "-q", "--hard", "ORIG_HEAD"]);
    lab.sh("other", &["pull", "-q", "--no-rebase", "--no-edit"]);

    // And move it around within one, which makes new commits with the same secret.
    lab.sh("repo", &["checkout", "-q", "-b", "feature", "HEAD~2"]);
    lab.write("repo/c", "three\n");
    lab.commit("repo", "on the side");
    lab.commit_unchecked("repo", "secret2", "another");
    lab.sh("repo", &["rebase", "-q", "main"]);
    lab.sh("repo", &["checkout", "-q", "main"]);
    lab.sh("repo", &["cherry-pick", "feature"]);
    lab.sh("repo", &["revert", "--no-edit", "HEAD"]);
    lab.sh("repo", &["revert", "--no-edit", "HEAD"]);
    lab.sh("repo", &["merge", "-q", "--no-ff", "--no-edit", "feature"]);
    lab.sh("repo", &["commit", "-q", "--amend", "--no-edit"]);
    lab.sh("repo", &["reset", "-q", "--hard", "HEAD~"]);
    lab.sh("repo", &["merge", "-q", "--squash", "feature"]);
    lab.sh("repo", &["reset", "-q", "--hard"]);
    lab.write("repo/d", "four\n");
    lab.sh("repo", &["add", "-A"]);
    lab.sh("repo", &["stash", "-q"]);
    lab.sh("repo", &["stash", "pop", "-q"]);
    lab.commit("repo", "four");
    lab.sh("repo", &["tag", "-a", "-m", "v", "v1"]);
    lab.sh("repo", &["worktree", "add", "-q", "../tree", "-b", "tree"]);
    lab.sh("repo", &["gc", "-q"]);
}

#[test]
fn a_merge_with_a_conflict_is_not_held_up_by_the_other_side() {
    let Some(lab) = Lab::new(STRICT) else { return };
    lab.sh("repo", &["checkout", "-q", "-b", "theirs"]);
    lab.commit_unchecked("repo", "secret", "has a secret");
    lab.write("repo/a", "theirs\n");
    lab.commit("repo", "theirs");
    lab.sh("repo", &["checkout", "-q", "main"]);
    lab.write("repo/a", "mine\n");
    lab.commit("repo", "mine");
    assert!(!lab.git("repo", &["merge", "-q", "theirs"]).ok);
    lab.write("repo/a", "both\n");
    lab.sh("repo", &["add", "-A"]);
    let done = lab.git("repo", &["commit", "-q", "--no-edit"]);
    assert!(done.ok, "{}", done.said);
}

#[test]
fn warns_about_a_password_by_its_name_only_when_asked_to_and_never_stops() {
    let password = ["Zq7", "!mPx", "2vK"].concat();
    for named in [false, true] {
        let Some(lab) = Lab::new(Extras { strict: false, named }) else { return };
        lab.write("repo/app.properties", &format!("a=1\ndb.password={password}\n"));
        lab.write("repo/b.py", &format!("token = \"{}\"\n", token()));
        lab.sh("repo", &["add", "app.properties"]);
        let done = lab.git("repo", &["commit", "-q", "-m", "x"]);
        assert!(done.ok && !done.said.contains(&password) && !done.said.contains("mPx"), "{}", done.said);
        assert_eq!(done.said.contains("app.properties:2  possible password  db.password"), named, "{}", done.said);
        // A known form is told by the form, once.
        lab.sh("repo", &["add", "b.py"]);
        let done = lab.git("repo", &["commit", "-q", "-m", "y"]);
        stopped(&done, "b.py:1  GitHub token");
        assert!(!done.said.contains("possible"), "{}", done.said);
    }
}

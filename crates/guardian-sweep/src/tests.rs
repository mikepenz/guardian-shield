use super::*;
use std::{fs, os::unix::fs::symlink};

/// A home folder, and what stands for the rest of the Mac, in a folder of their own.
struct Fixture {
    folder: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("home")).unwrap();
        Self { folder }
    }

    fn root(&self) -> PathBuf {
        fs::canonicalize(self.folder.path()).unwrap()
    }

    fn write(&self, path: &str, body: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn package(&self, folder: &str, name: &str, version: &str) {
        self.write(&format!("{folder}/package.json"), &format!(r#"{{"name":"{name}","version":"{version}"}}"#));
    }

    fn link(&self, path: &str, to: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(self.root().join(to), path).unwrap();
    }

    fn places(&self, processes: Vec<Process>) -> Places {
        Places { home: self.root().join("home"), system: self.root().join("system"), processes }
    }

    fn collect(&self) -> Collected {
        self.collect_running(Vec::new())
    }

    fn collect_running(&self, processes: Vec<Process>) -> Collected {
        let places = self.places(processes);
        collect(&places, &[self.root().join("home/code")], &AtomicBool::new(false))
    }

    /// `name version` of every copy, with `cached` after those in a cache, and the path below the fixture.
    fn copies(&self) -> Vec<String> {
        let root = self.root();
        let found = self.collect();
        let mut all: Vec<String> = found
            .copies
            .iter()
            .map(|((path, _), c)| {
                let path = path.strip_prefix(&root).unwrap().display();
                format!("{} {}{} @ {path}", c.package, c.version, if c.cached { " cached" } else { "" })
            })
            .collect();
        all.sort();
        all
    }
}

fn pin(ecosystem: &str, package: &str, version: &str) -> Pin {
    Pin { ecosystem: ecosystem.into(), package: package.into(), version: version.into() }
}

fn malware(ecosystem: &str, package: &str, version: &str) -> Malware {
    Malware { pin: pin(ecosystem, package, version), advisory: "MAL-0000-0001".into() }
}

#[test]
fn installed_npm_packages_of_every_tool() {
    let f = Fixture::new();
    f.package("home/code/app/node_modules/plain", "plain", "1.0.0");
    f.package("home/code/app/node_modules/plain/node_modules/inner", "inner", "2.0.0");
    f.package("home/code/app/node_modules/@scope/a", "@scope/a", "3.0.0");
    // Installed under another name than its own.
    f.package("home/code/app/node_modules/nickname", "real-name", "4.0.0");
    // pnpm: the package is in the store, the folder next to it is a link.
    f.package("home/code/web/node_modules/.pnpm/stored@5.0.0/node_modules/stored", "stored", "5.0.0");
    f.link("home/code/web/node_modules/stored", "home/code/web/node_modules/.pnpm/stored@5.0.0/node_modules/stored");
    f.package("home/code/web/node_modules/.bin/not-a-package", "not-a-package", "1.0.0");
    // Global installs, and a run of npx.
    f.package("system/opt/homebrew/lib/node_modules/brewed", "brewed", "6.0.0");
    f.package("home/.nvm/versions/node/v24.0.0/lib/node_modules/versioned", "versioned", "7.0.0");
    f.package("home/.npm/_npx/0123abcd/node_modules/ran-once", "ran-once", "8.0.0");
    assert_eq!(
        f.copies(),
        [
            "@scope/a 3.0.0 @ home/code/app/node_modules/@scope/a",
            "brewed 6.0.0 @ system/opt/homebrew/lib/node_modules/brewed",
            "inner 2.0.0 @ home/code/app/node_modules/plain/node_modules/inner",
            "plain 1.0.0 @ home/code/app/node_modules/plain",
            "ran-once 8.0.0 @ home/.npm/_npx/0123abcd/node_modules/ran-once",
            "real-name 4.0.0 @ home/code/app/node_modules/nickname",
            "stored 5.0.0 @ home/code/web/node_modules/.pnpm/stored@5.0.0/node_modules/stored",
            "versioned 7.0.0 @ home/.nvm/versions/node/v24.0.0/lib/node_modules/versioned",
        ]
    );
}

#[test]
fn cached_npm_packages_of_every_tool() {
    let f = Fixture::new();
    // npm: the entry of the index names the file with the content by its checksum.
    let entry = "\n0123\t{\"key\":\"make-fetch-happen:request-cache:https://registry.npmjs.org/kept/-/kept-1.0.0.tgz\",\"integrity\":\"sha512-AAECAwQFBgc=\"}";
    f.write("home/.npm/_cacache/index-v5/ab/cd/ef", entry);
    f.write("home/.npm/_cacache/content-v2/sha512/00/01/020304050607", "the download");
    f.write(
        "home/Library/Caches/Yarn/v6/npm-classic-2.0.0-0123-integrity/node_modules/classic/package.json",
        r#"{"name":"classic","version":"2.0.0"}"#,
    );
    f.write("home/.yarn/berry/cache/berry-npm-3.0.0-0123456789-abcdef0123.zip", "");
    f.write("home/code/app/.yarn/cache/kept-in-project-npm-4.0.0-0123456789-10c0.zip", "");
    f.write("home/.bun/install/cache/bunned@5.0.0@@@1/package.json", "{}");
    f.write("home/.bun/install/cache/@scope/b@6.0.0@@@1/package.json", "{}");
    assert_eq!(
        f.copies(),
        [
            "@scope/b 6.0.0 cached @ home/.bun/install/cache/@scope/b@6.0.0@@@1",
            "berry 3.0.0 cached @ home/.yarn/berry/cache/berry-npm-3.0.0-0123456789-abcdef0123.zip",
            "bunned 5.0.0 cached @ home/.bun/install/cache/bunned@5.0.0@@@1",
            "classic 2.0.0 cached @ home/Library/Caches/Yarn/v6/npm-classic-2.0.0-0123-integrity/node_modules/classic",
            "kept 1.0.0 cached @ home/.npm/_cacache/content-v2/sha512/00/01/020304050607",
            "kept-in-project 4.0.0 cached @ home/code/app/.yarn/cache/kept-in-project-npm-4.0.0-0123456789-10c0.zip",
        ]
    );
}

#[test]
fn python_packages_installed_and_cached() {
    let f = Fixture::new();
    f.write("home/code/app/.venv/lib/python3.13/site-packages/In_Venv-1.0.dist-info/METADATA", "");
    f.write("home/Library/Python/3.9/lib/python/site-packages/user_one-2.0.dist-info/METADATA", "");
    f.write("system/opt/homebrew/lib/python3.13/site-packages/brewed-3.0.dist-info/METADATA", "");
    f.write(
        "system/Library/Frameworks/Python.framework/Versions/3.12/lib/python3.12/site-packages/framework-4.0-py3.12.egg-info/PKG-INFO",
        "",
    );
    f.write("home/.local/pipx/venvs/tool/lib/python3.13/site-packages/piped-5.0.dist-info/METADATA", "");
    f.write("home/.cache/uv/wheels-v5/pypi/wheeled/6.0-py3-none-any.msgpack", "");
    f.write("home/.cache/uv/archive-v0/x1/unpacked-7.0.dist-info/METADATA", "");
    f.write("home/.cache/uv/sdists-v9/pypi/sourced/8.0/manifest", "");
    f.write("home/Library/Caches/pip/wheels/ab/cd/ef/built-9.0-py3-none-any.whl", "");
    assert_eq!(
        f.copies(),
        [
            "brewed 3.0 @ system/opt/homebrew/lib/python3.13/site-packages/brewed-3.0.dist-info",
            "built 9.0 cached @ home/Library/Caches/pip/wheels/ab/cd/ef/built-9.0-py3-none-any.whl",
            "framework 4.0 @ system/Library/Frameworks/Python.framework/Versions/3.12/lib/python3.12/site-packages/framework-4.0-py3.12.egg-info",
            "in-venv 1.0 @ home/code/app/.venv/lib/python3.13/site-packages/In_Venv-1.0.dist-info",
            "piped 5.0 @ home/.local/pipx/venvs/tool/lib/python3.13/site-packages/piped-5.0.dist-info",
            "sourced 8.0 cached @ home/.cache/uv/sdists-v9/pypi/sourced/8.0",
            "unpacked 7.0 cached @ home/.cache/uv/archive-v0/x1/unpacked-7.0.dist-info",
            "user-one 2.0 @ home/Library/Python/3.9/lib/python/site-packages/user_one-2.0.dist-info",
            "wheeled 6.0 cached @ home/.cache/uv/wheels-v5/pypi/wheeled/6.0-py3-none-any.msgpack",
        ]
    );
}

#[test]
fn links_are_not_followed_and_hostile_names_are_harmless() {
    let f = Fixture::new();
    f.package("elsewhere/node_modules/outside", "outside", "1.0.0");
    f.package("elsewhere/pkg", "linked", "1.0.0");
    f.link("home/code/app/node_modules", "elsewhere/node_modules");
    f.link("home/code/other/node_modules/linked", "elsewhere/pkg");
    f.link("home/.npm/_npx", "elsewhere");
    fs::create_dir_all(f.root().join("home/code/loop/node_modules/a")).unwrap();
    f.link("home/code/loop/node_modules/a/package.json", "elsewhere/pkg/package.json");
    // Names that would move the cursor or end a line are not names of packages.
    f.write("home/code/app2/node_modules/odd/package.json", r#"{"name":"a\u001b[2J","version":"1.0.0"}"#);
    f.write("home/code/app2/node_modules/long/package.json", &format!(r#"{{"name":"{}","version":"1.0.0"}}"#, "a".repeat(500)));
    f.write("home/code/app2/node_modules/broken/package.json", "{");
    assert_eq!(f.copies(), Vec::<String>::new());
    assert_eq!(shown("a\u{1b}[31m\nb"), "a?[31m?b");
}

#[test]
fn a_hit_says_how_much_it_says() {
    let f = Fixture::new();
    f.package("home/code/app/node_modules/installed", "installed", "1.0.0");
    // The same name in another version is no hit.
    f.package("home/code/app/node_modules/fine", "installed", "2.0.0");
    f.write("home/.yarn/berry/cache/cached-npm-1.0.0-0123456789-abcdef0123.zip", "");
    f.write(
        "home/code/app/package-lock.json",
        r#"{"lockfileVersion":3,"packages":{"node_modules/locked":{"version":"1.0.0"},"node_modules/installed":{"version":"1.0.0"}}}"#,
    );
    let site = "home/code/py/.venv/lib/python3.13/site-packages";
    f.write(&format!("{site}/starts-1.0.dist-info/RECORD"), "starts_init.pth,sha256=x,1\n");
    f.write(&format!("{site}/starts_init.pth"), "# inert\n");
    let found = f.collect();
    let asked = found.pins();
    assert!(asked.contains(&pin("npm", "locked", "1.0.0")) && asked.contains(&pin("npm", "installed", "2.0.0")), "{asked:?}");
    let answer = Answer {
        malware: vec![
            malware("npm", "installed", "1.0.0"),
            malware("npm", "cached", "1.0.0"),
            malware("npm", "locked", "1.0.0"),
            malware("pypi", "starts", "1.0"),
        ],
        records: Some(7),
        data_from: Some(100),
        revoke_warning: None,
    };
    let known = [Known { malware: malware("cargo", "only-in-history", "0.1.0"), projects: vec!["/gone/project".into()] }];
    let report = found.judge(Some(&answer), &known, 500);
    let hits: Vec<_> = report.hits.iter().map(|h| (h.level, h.pin.package.as_str(), h.copies.len(), h.listed_in.len())).collect();
    assert_eq!(
        hits,
        [
            (Level::Installed, "installed", 1, 1),
            (Level::Installed, "starts", 1, 0),
            (Level::Cached, "cached", 1, 0),
            (Level::Listed, "only-in-history", 0, 1),
            (Level::Listed, "locked", 0, 1),
        ]
    );
    assert!(report.hits[1].copies[0].also[0].ends_with("site-packages/starts_init.pth"), "{:?}", report.hits[1]);
    assert_eq!(
        (report.matched, report.checked.projects, report.checked.installed, report.checked.cached, report.checked.records),
        (true, 1, 3, 1, Some(7))
    );
    // Without the service, nothing can be told about the copies.
    let report = found.judge(None, &[], 500);
    assert!(!report.matched && report.hits.is_empty() && report.checked.records.is_none());
}

#[test]
fn what_was_not_checked_comes_from_the_run() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    f.write("home/code/locked/file", "");
    f.write("home/Library/pnpm/store/v3/x", "");
    let locked = f.root().join("home/code/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = f.collect().judge(Some(&Answer::default()), &[], 1);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    let all = report.not_checked.join("\n");
    assert!(all.contains("code/locked") && all.contains("Library/pnpm/store") && all.contains("unknown or new malware"), "{all}");
    assert!(report.hits.is_empty());
}

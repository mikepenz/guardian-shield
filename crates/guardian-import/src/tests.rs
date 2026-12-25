use super::*;
use guardian_registry::{Listing, Read, Registry, Request};
use std::{cmp::Ordering, os::unix::fs::symlink, time::SystemTime};

/// An ecosystem with the simplest possible files: a lockfile has one `name version` per line.
struct Fake;

static FAKE: &[&dyn Ecosystem] = &[&Fake];
const BY_PATH: Cache = Cache { folder: ".fake/files", depth: 2, read: Read::Nothing };
const BY_CONTENT: Cache = Cache { folder: ".fake/index", depth: 1, read: Read::All };

fn pin(package: &str, version: &str) -> Pin {
    Pin { package: package.into(), version: version.into() }
}

impl Ecosystem for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn name(&self) -> &'static str {
        "Fake"
    }
    fn osv(&self) -> &'static str {
        "Fake"
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[]
    }
    fn manifests(&self) -> &'static [&'static str] {
        &[]
    }
    fn classify(&self, _: &str, _: &str) -> Request {
        Request::Other
    }
    fn compare(&self, a: &str, b: &str) -> Ordering {
        a.cmp(b)
    }
    fn page(&self, _: &str, _: &str) -> String {
        String::new()
    }
    fn listing_url(&self, _: &str) -> Option<(&'static str, String)> {
        None
    }
    fn parse(&self, _: &[u8]) -> Option<Listing> {
        None
    }
    fn hide(&self, _: &[u8], _: &[bool]) -> Option<Vec<u8>> {
        None
    }
    fn registries(&self) -> &'static [Registry] {
        &[]
    }
    fn lockfiles(&self) -> &'static [&'static str] {
        &["fake.lock"]
    }
    fn locked(&self, _: &str, body: &[u8]) -> Vec<Pin> {
        String::from_utf8_lossy(body).lines().filter_map(|l| l.split_once(' ')).map(|(p, v)| pin(p, v)).collect()
    }
    fn is_settings(&self, file: &str) -> bool {
        file.ends_with(".conf")
    }
    fn hidden_settings(&self) -> &'static [&'static str] {
        &[".fake/own.toml"]
    }
    fn home_settings(&self) -> &'static [&'static str] {
        &[".fakerc", ".fake/own.toml", "Library/fake/conf.d"]
    }
    /// One address per line, after the name of a pin if there is one.
    fn repositories(&self, _: &str, body: &[u8]) -> Vec<Address> {
        String::from_utf8_lossy(body).lines().filter_map(|l| Address::parse(l.rsplit(' ').next()?)).collect()
    }
    fn forwarders(&self) -> &'static [&'static str] {
        &["old.fake.test"]
    }
    fn caches(&self) -> &'static [Cache] {
        &[BY_PATH, BY_CONTENT]
    }
    fn cached(&self, cache: &Cache, path: &str, body: &[u8]) -> Option<Pin> {
        if cache.read == Read::All {
            return self.locked("", body).pop();
        }
        let mut parts = path.split('/');
        Some(pin(parts.next()?, parts.next()?))
    }
}

fn write(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn age(root: &Path, file: &str, at: u64) {
    let file = File::options().write(true).open(root.join(file)).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at)).unwrap();
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    (dir, root)
}

fn scan(folders: &[PathBuf]) -> (Vec<Item>, Progress) {
    let last = Mutex::new(Progress::default());
    let items = projects_in(FAKE, folders, &AtomicBool::new(false), &|p| *last.lock().unwrap() = p).items;
    (items, last.into_inner().unwrap())
}

/// Package and project, the latter relative to `root`.
fn owners(items: &[Item], root: &Path) -> Vec<(String, String)> {
    let below = |p: &str| Path::new(p).strip_prefix(root).unwrap().to_string_lossy().into_owned();
    let mut out: Vec<_> = items.iter().map(|i| (i.package.clone(), below(&i.project))).collect();
    out.sort();
    out
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn a_project_is_the_nearest_git_root_else_the_outermost_manifest() {
    let (_dir, root) = folder();
    // Above the scanned folder and in it: neither makes one project of everything.
    write(&root, ".git/HEAD", "");
    write(&root, "code/package.json", "{}");
    let code = root.join("code");
    write(&code, "shop/.git/HEAD", "");
    write(&code, "shop/web/package.json", "{}");
    write(&code, "shop/web/fake.lock", "in-git 1");
    write(&code, "shop/.claude/worktrees/cart/.git", "gitdir: elsewhere");
    write(&code, "shop/.claude/worktrees/cart/web/fake.lock", "in-worktree 1");
    write(&code, "lib/package.json", "{}");
    write(&code, "lib/core/Cargo.toml", "");
    write(&code, "lib/core/deep/fake.lock", "in-manifests 1");
    write(&code, "plain/sub/fake.lock", "alone 1");
    write(&code, "fake.lock", "at-the-top 1");
    let expected = pairs(&[
        ("alone", "plain/sub"),
        ("at-the-top", ""),
        ("in-git", "shop"),
        ("in-manifests", "lib"),
        ("in-worktree", "shop/.claude/worktrees/cart"),
    ]);
    assert_eq!(owners(&scan(std::slice::from_ref(&code)).0, &code), expected);
}

#[test]
fn leaves_out_dependencies_hidden_folders_links_and_what_is_too_deep() {
    let (_dir, root) = folder();
    let (code, outside) = (root.join("code"), root.join("outside"));
    for skipped in
        ["node_modules", "target", "build", "dist", "out", ".git", ".gradle", ".venv", "venv", "__pycache__", "Pods", "DerivedData"]
    {
        write(&code, &format!("a/{skipped}/fake.lock"), "skipped 1");
    }
    for skipped in ["vendor", ".build", ".cache", ".hidden", "Tool.app"] {
        write(&code, &format!("a/{skipped}/fake.lock"), "skipped 1");
    }
    write(&outside, "fake.lock", "linked 1");
    symlink(&outside, code.join("a/folder-link")).unwrap();
    symlink(outside.join("fake.lock"), code.join("a/fake.lock")).unwrap();
    symlink(&code, code.join("a/loop")).unwrap();
    symlink(&code, root.join("code-link")).unwrap();
    let deepest = ["d"; DEPTH].join("/");
    write(&code, &format!("{deepest}/fake.lock"), "deep 1");
    write(&code, &format!("{deepest}/d/fake.lock"), "too-deep 1");
    let (items, progress) = scan(&[code.clone(), root.join("code-link"), root.join("missing")]);
    assert_eq!(owners(&items, &code), pairs(&[("deep", &deepest)]));
    assert_eq!((progress.folders, progress.lockfiles, progress.packages), (DEPTH + 2, 1, 1));
}

#[test]
fn skips_what_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, root) = folder();
    write(&root, "closed/fake.lock", "no 1");
    write(&root, "open/fake.lock", "yes 1");
    let closed = root.join("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let items = scan(std::slice::from_ref(&root)).0;
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(owners(&items, &root), pairs(&[("yes", "open")]));
}

#[test]
fn a_pin_counts_once_per_project_with_its_newest_file() {
    let (_dir, root) = folder();
    write(&root, "one/.git/HEAD", "");
    write(&root, "one/a/fake.lock", "x 1\nx 1\ny 1");
    write(&root, "one/b/fake.lock", "x 1");
    write(&root, "two/fake.lock", "x 1");
    age(&root, "one/a/fake.lock", 2000);
    age(&root, "one/b/fake.lock", 3000);
    age(&root, "two/fake.lock", 1000);
    // Folders that overlap are walked once.
    let (items, progress) = scan(&[root.join("one/a"), root.clone(), root.clone(), root.join("two")]);
    let got: Vec<_> = items.iter().map(|i| (i.project.ends_with("one"), i.package.as_str(), i.at)).collect();
    assert_eq!(got, [(true, "x", 3000), (true, "y", 2000), (false, "x", 1000)]);
    assert_eq!((progress.folders, progress.lockfiles, progress.packages), (5, 3, 3));
}

#[test]
fn a_folder_that_the_others_skip_is_walked_when_asked_for() {
    let (_dir, root) = folder();
    write(&root, "build/fake.lock", "x 1");
    assert_eq!(owners(&scan(&[root.clone(), root.join("build")]).0, &root), pairs(&[("x", "build")]));
}

#[test]
fn stops() {
    let (_dir, root) = folder();
    for n in 0..50 {
        write(&root, &format!("{n}/fake.lock"), "x 1");
    }
    let stop = AtomicBool::new(true);
    assert!(projects_in(FAKE, std::slice::from_ref(&root), &stop, &|_| {}).items.is_empty());
    // Stopped while the first folder is told about.
    let (stop, last) = (AtomicBool::new(false), Mutex::new(Progress::default()));
    let items = projects_in(FAKE, std::slice::from_ref(&root), &stop, &|p| {
        stop.store(true, Relaxed);
        *last.lock().unwrap() = p;
    })
    .items;
    assert!(items.is_empty());
    assert_eq!(last.into_inner().unwrap().folders, 1);
}

#[test]
fn does_not_open_files_that_are_too_large() {
    let (_dir, root) = folder();
    let grow = |file: &str, size: u64| File::options().write(true).open(root.join(file)).unwrap().set_len(size).unwrap();
    write(&root, "big/fake.lock", "big 1\n");
    grow("big/fake.lock", MAX_LOCKFILE + 1);
    write(&root, ".fake/index/big", "big 1\n");
    grow(".fake/index/big", MAX_CACHE_ENTRY + 1);
    write(&root, ".fake/index/small", "small 1\n");
    // Only the path counts here, so the size does not matter.
    write(&root, ".fake/files/huge/1/file", "");
    grow(".fake/files/huge/1/file", MAX_CACHE_ENTRY + 1);
    assert!(scan(std::slice::from_ref(&root)).0.is_empty());
    let cached = caches_in(FAKE, &root, &AtomicBool::new(false));
    assert_eq!(cached.iter().map(|i| i.package.as_str()).collect::<Vec<_>>(), ["huge", "small"]);
}

#[test]
fn a_cache_counts_each_pin_once_and_only_as_deep_as_it_says() {
    let (_dir, root) = folder();
    write(&root, ".fake/files/a/1/one", "");
    write(&root, ".fake/files/a/1/two", "");
    write(&root, ".fake/files/b/1/too/deep", "");
    write(&root, ".fake/files/build/.2/one", "");
    write(&root, ".fake/index/x/y", "a 1");
    write(&root, "outside/1/one", "");
    symlink(root.join("outside"), root.join(".fake/files/linked")).unwrap();
    age(&root, ".fake/files/a/1/one", 3000);
    age(&root, ".fake/files/a/1/two", 1000);
    age(&root, ".fake/files/build/.2/one", 1000);
    age(&root, ".fake/index/x/y", 2000);
    let got = caches_in(FAKE, &root, &AtomicBool::new(false));
    let got: Vec<_> = got.iter().map(|i| (i.project.as_str(), i.package.as_str(), i.version.as_str(), i.at)).collect();
    assert_eq!(got, [("", "a", "1", 3000), ("", "build", ".2", 1000)]);
    assert!(caches_in(FAKE, &root, &AtomicBool::new(true)).is_empty());
}

#[test]
fn finds_the_usual_folders_that_exist() {
    let (_dir, home) = folder();
    write(&home, "code/x", "");
    write(&home, "Development/x", "");
    write(&home, "Documents/x", "");
    write(&home, "src", "a file");
    symlink(home.join("Documents"), home.join("Projects")).unwrap();
    assert_eq!(usual_folders(&home), [home.join("Development"), home.join("code")]);
}

/// Address and places of each repository, the latter relative to `root`.
fn named(found: &[Repository], root: &Path) -> Vec<(String, Vec<String>)> {
    let below = |p: &String| Path::new(p).strip_prefix(root).unwrap().to_string_lossy().into_owned();
    found.iter().map(|r| (r.address.to_string(), r.places.iter().map(below).collect())).collect()
}

fn listed(expected: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    expected.iter().map(|(a, places)| (a.to_string(), places.iter().map(|p| p.to_string()).collect())).collect()
}

fn walk(folders: &[PathBuf]) -> Found {
    projects_in(FAKE, folders, &AtomicBool::new(false), &|_| {})
}

#[test]
fn projects_name_their_repositories() {
    let (_dir, root) = folder();
    write(&root, "shop/.git/HEAD", "");
    write(&root, "shop/web/a.conf", "https://b.test\nhttps://a.test");
    write(&root, "shop/api/a.conf", "https://a.test/");
    write(&root, "tool/fake.lock", "x https://a.test");
    // Hidden files are looked up where there is a manifest, and only there.
    write(&root, "crate/Cargo.toml", "");
    write(&root, "crate/.fake/own.toml", "https://hidden.test");
    write(&root, "plain/.fake/own.toml", "https://no.test");
    // No links, neither as the file nor on the way to it, and nothing large.
    write(&root, "linked/Cargo.toml", "");
    symlink(root.join("crate/.fake"), root.join("linked/.fake")).unwrap();
    write(&root, "linked2/Cargo.toml", "");
    fs::create_dir_all(root.join("linked2/.fake")).unwrap();
    symlink(root.join("plain/.fake/own.toml"), root.join("linked2/.fake/own.toml")).unwrap();
    symlink(root.join("plain/.fake/own.toml"), root.join("linked/a.conf")).unwrap();
    write(&root, "large/a.conf", "https://no.test");
    File::options().write(true).open(root.join("large/a.conf")).unwrap().set_len(MAX_SETTINGS + 1).unwrap();
    write(&root, "other/notes.txt", "https://no.test");
    let found = walk(std::slice::from_ref(&root));
    let expected = listed(&[("https://a.test/", &["shop", "tool"]), ("https://b.test/", &["shop"]), ("https://hidden.test/", &["crate"])]);
    assert_eq!(named(&found.repositories, &root), expected);
    assert_eq!(found.items.iter().map(|i| i.package.as_str()).collect::<Vec<_>>(), ["x"]);
}

#[test]
fn leaves_out_the_public_repositories_and_those_on_this_mac() {
    let (_dir, root) = folder();
    let body = "https://registry.npmjs.org/\nhttps://registry.yarnpkg.com\nhttps://old.fake.test/x\nhttp://localhost:8081\nhttp://127.0.0.1\n\
        http://registry.npmjs.org\nhttps://registry.npmjs.org:8443\nhttp://old.fake.test\nhttps://registry.npmjs.org.evil.test";
    write(&root, "a/a.conf", body);
    let found = walk(std::slice::from_ref(&root)).repositories;
    let addresses: Vec<_> = found.iter().map(|r| r.address.to_string()).collect();
    let expected = [
        "http://old.fake.test/",
        "http://registry.npmjs.org/",
        "https://registry.npmjs.org:8443/",
        "https://registry.npmjs.org.evil.test/",
    ];
    assert_eq!(addresses, expected);
}

#[test]
fn the_settings_of_the_person_name_repositories() {
    let (_dir, home) = folder();
    write(&home, ".fakerc", "https://a.test");
    write(&home, ".fake/own.toml", "https://a.test");
    write(&home, "Library/fake/conf.d/b.conf", "https://b.test");
    write(&home, "Library/fake/conf.d/off.txt", "https://no.test");
    write(&home, "Library/fake/conf.d/deeper/c.conf", "https://no.test");
    let expected = listed(&[("https://a.test/", &[".fake/own.toml", ".fakerc"]), ("https://b.test/", &["Library/fake/conf.d/b.conf"])]);
    assert_eq!(named(&settings_in(FAKE, &home), &home), expected);

    // Settings that are kept elsewhere, with links to them.
    let (_dir, other) = folder();
    symlink(home.join(".fakerc"), other.join(".fakerc")).unwrap();
    symlink(home.join(".fake"), other.join(".fake")).unwrap();
    symlink(home.join("Library"), other.join("Library")).unwrap();
    assert_eq!(named(&settings_in(FAKE, &other), &other), expected);
}

#[test]
fn joins_two_lists() {
    let repository = |ecosystem, address: &str, places: &[&str]| Repository {
        ecosystem,
        address: Address::parse(address).unwrap(),
        places: places.iter().map(|p| p.to_string()).collect(),
    };
    let first = vec![repository("npm", "https://a.test", &["/b", "/c"]), repository("pypi", "https://a.test", &["/p"])];
    let second = vec![repository("npm", "https://a.test/", &["/a", "/b"])];
    let expected = [repository("npm", "https://a.test", &["/a", "/b", "/c"]), repository("pypi", "https://a.test", &["/p"])];
    assert_eq!(merge(first, second), expected);
}

#[test]
fn no_login_of_any_tool_is_kept() {
    let (_dir, root) = folder();
    let url = "https://SECRET:SECRET@repo.corp.test/team";
    let files = [
        (".npmrc", format!("registry={url}\n//repo.corp.test/:_authToken=SECRET\n")),
        (".yarnrc", format!("registry \"{url}\"\n")),
        (".yarnrc.yml", format!("npmRegistryServer: {url}\nnpmAuthToken: SECRET\n")),
        (".bunfig.toml", format!("[install]\nregistry = {{ url = \"{url}\", token = \"SECRET\" }}\n")),
        ("pnpm-workspace.yaml", format!("registry: {url}\n")),
        ("yarn.lock", format!("  resolved \"{url}/a/-/a-1.0.0.tgz\"\n")),
        (".config/pip/pip.conf", format!("[global]\nindex-url = {url}\n")),
        (".config/uv/uv.toml", format!("index-url = \"{url}\"\n")),
        ("requirements.txt", format!("-i {url}\n")),
        (".cargo/config.toml", format!("[registries.a]\nindex = \"sparse+{url}\"\ntoken = \"SECRET\"\n")),
        ("Cargo.lock", format!("source = \"sparse+{url}\"\n")),
        (".m2/settings.xml", format!("<settings><mirrors><mirror><url>{url}</url></mirror></mirrors></settings>")),
        (".gradle/init.gradle", format!("maven {{ url '{url}'; credentials {{ password 'SECRET' }} }}")),
    ];
    for (file, body) in &files {
        write(&root, file, body);
    }
    write(&root, "Cargo.toml", "");
    let home = settings_in(guardian_registry::ALL, &root);
    let walked = projects_in(guardian_registry::ALL, std::slice::from_ref(&root), &AtomicBool::new(false), &|_| {});
    let all = merge(home, walked.repositories);
    let seen: BTreeSet<&str> = all.iter().map(|r| r.ecosystem).collect();
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["cargo", "maven", "npm", "pypi"]);
    for r in &all {
        assert_eq!(r.address.shown(), "https://repo.corp.test/team", "{r:?}");
        assert!(!format!("{r:?}{}", r.address).contains("SECRET"), "{r:?}");
    }
}

#[test]
fn a_lockfile_of_xcode_belongs_to_the_folder_of_the_project() {
    let (_dir, root) = folder();
    let resolved = |commit: &str| {
        format!(
            r#"{{"pins":[{{"identity":"a","kind":"remoteSourceControl","location":"https://github.com/x/a.git","state":{{"revision":"{commit}","version":"1.0.0"}}}}],"version":3}}"#
        )
    };
    let (a, b) = ("a".repeat(40), "b".repeat(40));
    // Xcode without Git, Xcode in a Git repository, a package.
    let files = [
        ("bare/App.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved", &a),
        ("repo/ios/App.xcworkspace/xcshareddata/swiftpm/Package.resolved", &b),
        ("repo/lib/Package.resolved", &a),
    ];
    for (file, commit) in files {
        write(&root, file, &resolved(commit));
    }
    write(&root, "repo/.git/HEAD", "");
    age(&root, files[2].0, 100);
    let swift = [guardian_registry::by_id("swift").unwrap()];
    let found = projects_in(&swift, std::slice::from_ref(&root), &AtomicBool::new(false), &|_| {});
    assert_eq!(owners(&found.items, &root), pairs(&[("github.com/x/a", "bare"), ("github.com/x/a", "repo")]));
    let stamps: Vec<_> = found
        .stamps
        .iter()
        .map(|s| (Path::new(&s.project).strip_prefix(&root).unwrap().to_str().unwrap(), &s.stands_for, s.at == 100))
        .collect();
    assert_eq!(stamps, [("bare", &a, false), ("repo", &a, true), ("repo", &b, false)]);
    assert!(found.repositories.is_empty(), "a server of Git is nothing to check downloads of");
}

//! How fast text is searched for secrets. The commit hook runs `forms::find` and `named::find` on every added line, and
//! the audit runs `scan` over the home folder and every project, so these decide how long a commit or an audit takes.

use guardian_bench::{Suite, black_box, data};
use guardian_secrets::{forms, named, scan};
use std::{fs, path::Path};

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

/// Made-up tokens of known forms. Built from parts, so that this file holds none.
fn tokens() -> Vec<String> {
    let mut rng = data::Rng::new(7);
    vec![
        format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17"),
        format!("{}{}", concat!("AK", "IA"), "QZ7VK9MWP2RT4YB8"),
        format!("{}{}", concat!("sk", "-ant-api03-"), rng.alphanumeric(93)),
        format!("{}{}", concat!("np", "m_"), rng.alphanumeric(36)),
        format!(
            "{}{}",
            concat!("xox", "b-"),
            format!("{}-{}-{}", rng.below(999_999_999_999), rng.below(999_999_999_999), rng.alphanumeric(24))
        ),
        format!("-----BEGIN {}KEY-----\n{}\n{}\n-----END {}KEY-----", "PRIVATE ", rng.base64(64), rng.base64(64), "PRIVATE "),
    ]
}

fn put(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A home folder as developers have it, and projects that hold many files, most of them of no interest.
fn home(projects: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let t = tokens();
    put(dir.path(), ".npmrc", &format!("//registry.npmjs.org/:_authToken={}\n", t[3]));
    put(dir.path(), ".zshrc", &format!("{}export GITHUB_TOKEN={}\n", data::source_code(20_000, 1), t[0]));
    put(
        dir.path(),
        ".aws/credentials",
        &format!("[default]\naws_access_key_id = {}\naws_secret_access_key = {}\n", t[1], "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
    );
    put(dir.path(), ".config/gh/hosts.yml", &format!("github.com:\n    oauth_token: {}\n", t[0]));
    for i in 0..projects {
        let p = format!("work/project-{i}");
        put(dir.path(), &format!("{p}/.env"), &format!("API_KEY={}\nDEBUG=1\n", t[2]));
        put(dir.path(), &format!("{p}/package.json"), "{\"name\":\"x\"}");
        for f in 0..30 {
            put(dir.path(), &format!("{p}/src/f{f}.rs"), &data::source_code(4_000, f));
        }
        put(dir.path(), &format!("{p}/node_modules/dep/index.js"), &data::source_code(4_000, 9));
        put(dir.path(), &format!("{p}/a/b/c/.env.local"), "X=1\n");
    }
    dir
}

/// The sources of this repository: real code, with real names that sound like secrets.
fn repository() -> String {
    fn walk(dir: &Path, out: &mut String) {
        let mut entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push_str(&fs::read_to_string(path).unwrap_or_default());
            }
        }
    }
    let mut out = String::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut out);
    out
}

fn main() {
    let mut s = Suite::new("guardian-secrets");
    let t = tokens();
    let mb = 1 << 20;

    // The usual commit: no secret in it. This is the case that has to be fast.
    let code = data::source_code(mb, 1);
    s.bench_bytes("forms/clean code 1 MiB", code.len() as u64, || forms::find(black_box(&code)));
    let real = repository();
    s.bench_bytes("forms/this repository's sources", real.len() as u64, || forms::find(black_box(&real)));
    s.bench_bytes("named/this repository's sources", real.len() as u64, || named::find("src/lib.rs", black_box(&real)));
    let small = data::source_code(8 << 10, 2);
    s.bench_bytes("forms/clean code 8 KiB (typical commit)", small.len() as u64, || forms::find(black_box(&small)));
    let minified = data::minified(mb, 3);
    s.bench_bytes("forms/minified single line 1 MiB", minified.len() as u64, || forms::find(black_box(&minified)));
    let lock = data::lockfile(4000, 4);
    s.bench_bytes("forms/lockfile 4000 packages", lock.len() as u64, || forms::find(black_box(&lock)));
    let dense = data::with_secrets(&code, &t, 2_000);
    s.bench_bytes("forms/secret every 2 KB, 1 MiB", dense.len() as u64, || forms::find(black_box(&dense)));
    let sparse = data::with_secrets(&code, &t, 100_000);
    s.bench_bytes("forms/secret every 100 KB, 1 MiB", sparse.len() as u64, || forms::find(black_box(&sparse)));

    // By name only. Settings files are the hard case, since nearly every line has a mark.
    let settings = data::settings(20_000, 5);
    s.bench_bytes("named/settings 20000 lines (yaml)", settings.len() as u64, || named::find("config/app.yml", black_box(&settings)));
    s.bench_bytes("named/clean code 1 MiB", code.len() as u64, || named::find("src/lib.rs", black_box(&code)));
    s.bench_bytes("named/minified single line 1 MiB", minified.len() as u64, || named::find("src/app.js", black_box(&minified)));
    s.bench_bytes("named/lockfile 4000 packages", lock.len() as u64, || named::find("data/list.json", black_box(&lock)));

    // The audit.
    if s.wants("scan/") {
        let small = home(10);
        let (home, projects) = (small.path().to_owned(), [small.path().join("work")]);
        s.bench("scan/home + 10 projects (330 files)", || scan(black_box(&home), black_box(&projects)));
        let big = home_big();
        let (home, projects) = (big.path().to_owned(), [big.path().join("work")]);
        s.bench("scan/home + 300 projects (9900 files)", || scan(black_box(&home), black_box(&projects)));
    }
    s.finish();
}

fn home_big() -> tempfile::TempDir {
    home(300)
}

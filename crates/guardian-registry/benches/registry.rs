//! Listings are read and rewritten for every package that a build asks for, and can be tens of MB. Lockfiles are read
//! for every project found. These are the largest single costs of an install that goes through the proxy.

use guardian_bench::{Suite, black_box, data::Rng};
use guardian_registry::{ALL, Ecosystem, classify};

#[global_allocator]
static ALLOCATOR: guardian_bench::Counting = guardian_bench::Counting;

fn eco(id: &str) -> &'static dyn Ecosystem {
    *ALL.iter().find(|e| e.id() == id).expect("ecosystem exists")
}

fn iso(i: usize) -> String {
    format!("20{:02}-{:02}-{:02}T10:11:12.000Z", 15 + i / 365 % 11, 1 + i / 30 % 12, 1 + i % 28)
}

/// The full document of a package with `n` versions, as the registry sends it: about 2 KB for each.
fn npm(n: usize) -> String {
    let mut rng = Rng::new(1);
    let (mut versions, mut time) =
        (String::new(), String::from("\"created\":\"2015-01-01T00:00:00.000Z\",\"modified\":\"2026-12-01T00:00:00.000Z\""));
    for i in 0..n {
        let v = format!("{}.{}.{}", i / 100, i / 10 % 10, i % 10);
        let deps: String = (0..8).map(|d| format!("\"dep-{d}\":\"^{}.0.0\"", d + 1)).collect::<Vec<_>>().join(",");
        versions.push_str(&format!(
            "{}\"{v}\":{{\"name\":\"left-pad\",\"version\":\"{v}\",\"description\":\"String left pad, with a description of some length so that it looks real\",\"main\":\"index.js\",\"scripts\":{{\"test\":\"node test\",\"build\":\"tsc\"}},\"repository\":{{\"type\":\"git\",\"url\":\"git+https://github.com/example/left-pad.git\"}},\"keywords\":[\"pad\",\"string\",\"left\"],\"author\":\"Someone <someone@example.org>\",\"license\":\"MIT\",\"dependencies\":{{{deps}}},\"devDependencies\":{{\"tap\":\"^12.0.0\"}},\"gitHead\":\"{}\",\"_id\":\"left-pad@{v}\",\"dist\":{{\"integrity\":\"sha512-{}A==\",\"shasum\":\"{}\",\"tarball\":\"https://registry.npmjs.org/left-pad/-/left-pad-{v}.tgz\",\"fileCount\":12,\"unpackedSize\":23456,\"signatures\":[{{\"keyid\":\"SHA256:jl3bwswu80PjjokCgh0o2w5c2U4LhQAE57gj9cz1kzA\",\"sig\":\"{}\"}}]}},\"maintainers\":[{{\"name\":\"someone\",\"email\":\"someone@example.org\"}}]}}",
            if i > 0 { "," } else { "" },
            rng.hex(40),
            rng.base64(85),
            rng.hex(40),
            rng.base64(96),
        ));
        time.push_str(&format!(",\"{v}\":\"{}\"", iso(i)));
    }
    let last = format!("{}.{}.{}", (n - 1) / 100, (n - 1) / 10 % 10, (n - 1) % 10);
    format!(
        "{{\"_id\":\"left-pad\",\"name\":\"left-pad\",\"dist-tags\":{{\"latest\":\"{last}\"}},\"versions\":{{{versions}}},\"time\":{{{time}}},\"readme\":\"{}\"}}",
        "Readme text. ".repeat(200)
    )
}

fn pypi(n: usize) -> String {
    let mut rng = Rng::new(2);
    let (mut files, mut versions) = (Vec::new(), Vec::new());
    for i in 0..n {
        let v = format!("{}.{}.{}", i / 100, i / 10 % 10, i % 10);
        versions.push(format!("\"{v}\""));
        for (kind, name) in [("sdist", format!("pkg-{v}.tar.gz")), ("wheel", format!("pkg-{v}-py3-none-any.whl"))] {
            files.push(format!(
                "{{\"filename\":\"{name}\",\"url\":\"https://files.pythonhosted.org/packages/{}/{name}\",\"hashes\":{{\"sha256\":\"{}\"}},\"requires-python\":\">=3.8\",\"size\":{},\"upload-time\":\"{}\",\"yanked\":false,\"core-metadata\":{{\"sha256\":\"{}\"}},\"kind\":\"{kind}\"}}",
                rng.hex(40), rng.hex(64), 10_000 + i, iso(i), rng.hex(64)
            ));
        }
    }
    format!(
        "{{\"meta\":{{\"api-version\":\"1.1\"}},\"name\":\"pkg\",\"files\":[{}],\"versions\":[{}]}}",
        files.join(","),
        versions.join(",")
    )
}

fn maven(n: usize) -> String {
    let versions: String = (0..n).map(|i| format!("      <version>{}.{}.{}</version>\n", i / 100, i / 10 % 10, i % 10)).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>org.example</groupId>\n  <artifactId>lib</artifactId>\n  <versioning>\n    <latest>9.9.9</latest>\n    <release>9.9.9</release>\n    <versions>\n{versions}    </versions>\n    <lastUpdated>20261201101112</lastUpdated>\n  </versioning>\n</metadata>\n"
    )
}

fn cargo(n: usize) -> String {
    let mut rng = Rng::new(4);
    (0..n)
        .map(|i| format!("{{\"name\":\"serde\",\"vers\":\"{}.{}.{}\",\"deps\":[{{\"name\":\"serde_derive\",\"req\":\"^1\",\"features\":[],\"optional\":true,\"default_features\":true,\"target\":null,\"kind\":\"normal\"}}],\"cksum\":\"{}\",\"features\":{{\"derive\":[\"serde_derive\"],\"std\":[]}},\"yanked\":false,\"pubtime\":\"{}\",\"rust_version\":\"1.60\"}}\n", i / 100, i / 10 % 10, i % 10, rng.hex(64), iso(i)))
        .collect()
}

fn ruby(n: usize) -> String {
    let mut rng = Rng::new(5);
    let lines: String = (0..n)
        .map(|i| {
            format!(
                "{}.{}.{} rack:>= 2&< 4,json:~> 2.0|checksum:{},ruby:>= 2.7.0,created_at:{}\n",
                i / 100,
                i / 10 % 10,
                i % 10,
                rng.hex(64),
                iso(i)
            )
        })
        .collect();
    format!("---\n{lines}")
}

fn npm_lock(n: usize) -> String {
    let mut rng = Rng::new(6);
    let packages: String = (0..n)
        .map(|i| format!(",\"node_modules/pkg-{i}\":{{\"version\":\"{}.{}.{}\",\"resolved\":\"https://registry.npmjs.org/pkg-{i}/-/pkg-{i}-1.0.0.tgz\",\"integrity\":\"sha512-{}==\",\"dependencies\":{{\"a\":\"^1\"}},\"engines\":{{\"node\":\">=12\"}}}}", i % 9, i % 30, i % 20, rng.base64(86)))
        .collect();
    format!("{{\"name\":\"app\",\"lockfileVersion\":3,\"requires\":true,\"packages\":{{\"\":{{\"name\":\"app\"}}{packages}}}}}")
}

fn cargo_lock(n: usize) -> String {
    let mut rng = Rng::new(7);
    let packages: String = (0..n)
        .map(|i| format!("[[package]]\nname = \"crate-{i}\"\nversion = \"{}.{}.{}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{}\"\ndependencies = [\n \"serde\",\n \"tokio\",\n]\n\n", i % 9, i % 30, i % 20, rng.hex(64)))
        .collect();
    format!("version = 4\n\n{packages}")
}

/// Hides the newest `few` of `n` releases, as when a handful are too new.
fn newest(n: usize, few: usize) -> Vec<bool> {
    (0..n).map(|i| i + few >= n).collect()
}

fn main() {
    let mut s = Suite::new("guardian-registry");

    if s.wants("npm/") {
        let (npm_e, doc) = (eco("npm"), npm(1500));
        let doc = doc.as_bytes();
        let n = npm_e.parse(doc).unwrap().releases.len();
        let small = npm(30);
        println!("  (npm document of 1500 versions: {:.1} MiB)", doc.len() as f64 / (1 << 20) as f64);
        s.bench_bytes("npm/parse 1500 versions", doc.len() as u64, || npm_e.parse(black_box(doc)).unwrap());
        s.bench_bytes("npm/parse 30 versions (typical package)", small.len() as u64, || npm_e.parse(black_box(small.as_bytes())).unwrap());
        let (few, all, none) = (newest(n, 3), vec![true; n], vec![false; n]);
        s.bench_bytes("npm/hide 3 newest of 1500", doc.len() as u64, || npm_e.hide(black_box(doc), &few).unwrap());
        s.bench_bytes("npm/hide all of 1500", doc.len() as u64, || npm_e.hide(black_box(doc), &all).unwrap());
        s.bench_bytes("npm/hide none of 1500", doc.len() as u64, || npm_e.hide(black_box(doc), &none).unwrap());
        s.bench_bytes("npm/localize 1500 versions (mirror)", doc.len() as u64, || npm_e.localize(black_box(doc)).unwrap());
        s.bench("npm/proof of one version (checksum + signature)", || {
            npm_e.proof(black_box(doc), "left-pad", "7.5.0", "left-pad-7.5.0.tgz").unwrap()
        });
        let lock = npm_lock(4000);
        s.bench_bytes("npm/locked package-lock.json 4000 packages", lock.len() as u64, || {
            npm_e.locked("package-lock.json", black_box(lock.as_bytes()))
        });
    }
    if s.wants("pypi/") {
        let (e, doc) = (eco("pypi"), pypi(800));
        println!("  (pypi document of 1600 files: {:.1} MiB)", doc.len() as f64 / (1 << 20) as f64);
        let n = e.parse(doc.as_bytes()).unwrap().releases.len();
        s.bench_bytes("pypi/parse 1600 files", doc.len() as u64, || e.parse(black_box(doc.as_bytes())).unwrap());
        let few = newest(n, 4);
        s.bench_bytes("pypi/hide 4 newest files", doc.len() as u64, || e.hide(black_box(doc.as_bytes()), &few).unwrap());
        s.bench_bytes("pypi/present as HTML for older clients", doc.len() as u64, || {
            e.present(black_box(doc.as_bytes()), "text/html").unwrap()
        });
        s.bench_bytes("pypi/localize (mirror)", doc.len() as u64, || e.localize(black_box(doc.as_bytes())).unwrap());
        s.bench("pypi/proof of one file", || e.proof(black_box(doc.as_bytes()), "pkg", "3.3.3", "pkg-3.3.3.tar.gz"));
    }
    if s.wants("maven/") {
        let (e, doc) = (eco("maven"), maven(1500));
        let n = e.parse(doc.as_bytes()).unwrap().releases.len();
        s.bench_bytes("maven/parse 1500 versions", doc.len() as u64, || e.parse(black_box(doc.as_bytes())).unwrap());
        let few = newest(n, 3);
        s.bench_bytes("maven/hide 3 newest of 1500", doc.len() as u64, || e.hide(black_box(doc.as_bytes()), &few).unwrap());
    }
    if s.wants("cargo/") {
        let (e, doc) = (eco("cargo"), cargo(600));
        let n = e.parse(doc.as_bytes()).unwrap().releases.len();
        s.bench_bytes("cargo/parse 600 versions", doc.len() as u64, || e.parse(black_box(doc.as_bytes())).unwrap());
        let few = newest(n, 3);
        s.bench_bytes("cargo/hide 3 newest of 600", doc.len() as u64, || e.hide(black_box(doc.as_bytes()), &few).unwrap());
        s.bench("cargo/proof of one version (last)", || e.proof(black_box(doc.as_bytes()), "serde", "5.9.9", "").is_some());
        let lock = cargo_lock(1500);
        s.bench_bytes("cargo/locked Cargo.lock 1500 packages", lock.len() as u64, || e.locked("Cargo.lock", black_box(lock.as_bytes())));
    }
    if s.wants("ruby/") {
        let (e, doc) = (eco("rubygems"), ruby(600));
        let n = e.parse(doc.as_bytes()).unwrap().releases.len();
        s.bench_bytes("ruby/parse 600 versions", doc.len() as u64, || e.parse(black_box(doc.as_bytes())).unwrap());
        let few = newest(n, 3);
        s.bench_bytes("ruby/hide 3 newest of 600", doc.len() as u64, || e.hide(black_box(doc.as_bytes()), &few).unwrap());
        s.bench_bytes("ruby/etag (md5 of the body)", doc.len() as u64, || e.etag(black_box(doc.as_bytes())).unwrap());
    }

    // For every request, before anything else is known about it.
    let (npm_e, pypi_e, maven_e) = (eco("npm"), eco("pypi"), eco("maven"));
    s.bench("classify/npm listing", || classify(npm_e, "registry.npmjs.org", black_box("/@babel%2fcore")));
    s.bench("classify/npm tarball", || classify(npm_e, "registry.npmjs.org", black_box("/@babel/core/-/core-7.24.0.tgz")));
    s.bench("classify/pypi listing", || classify(pypi_e, "pypi.org", black_box("/simple/Django/")));
    s.bench("classify/maven jar", || {
        classify(maven_e, "repo.maven.apache.org", black_box("/maven2/org/apache/commons/commons-lang3/3.14.0/commons-lang3-3.14.0.jar"))
    });
    s.bench("classify/unrelated path", || classify(npm_e, "registry.npmjs.org", black_box("/-/npm/v1/keys")));
    s.finish();
}

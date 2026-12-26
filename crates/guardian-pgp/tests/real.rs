//! Real artifacts and keys from the public servers. Needs the network and `curl`:
//! `cargo test -p guardian-pgp --test real -- --ignored --nocapture`

use guardian_pgp::{Key, Problem, Signature, Verifier};
use std::{collections::HashMap, fs, io::Read, path::Path, process::Command};

const CENTRAL: &str = "https://repo.maven.apache.org/maven2";
const GOOGLE: &str = "https://dl.google.com/android/maven2";

const ARTIFACTS: &[(&str, &str)] = &[
    (CENTRAL, "com/squareup/okio/okio-jvm/3.9.0/okio-jvm-3.9.0.jar"),
    (CENTRAL, "junit/junit/4.12/junit-4.12.jar"),
    (CENTRAL, "commons-io/commons-io/2.4/commons-io-2.4.jar"),
    (CENTRAL, "com/google/guava/guava/33.0.0-jre/guava-33.0.0-jre.module"),
    (CENTRAL, "org/apache/maven/maven-core/3.9.6/maven-core-3.9.6.jar"),
    (CENTRAL, "org/jetbrains/kotlin/kotlin-stdlib/2.0.0/kotlin-stdlib-2.0.0.pom"),
    (CENTRAL, "commons-logging/commons-logging/1.1.1/commons-logging-1.1.1.jar"),
    (CENTRAL, "commons-lang/commons-lang/2.4/commons-lang-2.4.jar"),
    (CENTRAL, "commons-codec/commons-codec/1.4/commons-codec-1.4.jar"),
    (CENTRAL, "org/apache/velocity/velocity/1.6.4/velocity-1.6.4.jar"),
    (CENTRAL, "com/google/guava/guava/r09/guava-r09.jar"),
    (CENTRAL, "org/codehaus/jackson/jackson-core-asl/1.9.13/jackson-core-asl-1.9.13.jar"),
    (CENTRAL, "org/hamcrest/hamcrest-core/1.3/hamcrest-core-1.3.jar"),
    (CENTRAL, "org/apache/httpcomponents/httpclient/4.5.14/httpclient-4.5.14.jar"),
    (CENTRAL, "org/apache/commons/commons-lang3/3.14.0/commons-lang3-3.14.0.jar"),
    (CENTRAL, "org/slf4j/slf4j-api/2.0.13/slf4j-api-2.0.13.jar"),
    (CENTRAL, "ch/qos/logback/logback-classic/1.5.3/logback-classic-1.5.3.jar"),
    (CENTRAL, "com/fasterxml/jackson/core/jackson-databind/2.17.0/jackson-databind-2.17.0.jar"),
    (CENTRAL, "com/google/code/gson/gson/2.10.1/gson-2.10.1.jar"),
    (CENTRAL, "org/springframework/spring-core/6.1.5/spring-core-6.1.5.jar"),
    (CENTRAL, "io/netty/netty-common/4.1.108.Final/netty-common-4.1.108.Final.jar"),
    (CENTRAL, "io/netty/netty-common/4.2.7.Final/netty-common-4.2.7.Final.jar"),
    (CENTRAL, "org/ow2/asm/asm/9.7/asm-9.7.jar"),
    (CENTRAL, "com/squareup/okhttp3/okhttp/4.12.0/okhttp-4.12.0.jar"),
    (CENTRAL, "org/mockito/mockito-core/5.11.0/mockito-core-5.11.0.jar"),
    (CENTRAL, "org/projectlombok/lombok/1.18.36/lombok-1.18.36.jar"),
    (CENTRAL, "com/google/protobuf/protobuf-java/4.29.0/protobuf-java-4.29.0.jar"),
    (CENTRAL, "org/jetbrains/kotlinx/kotlinx-coroutines-core-jvm/1.9.0/kotlinx-coroutines-core-jvm-1.9.0.jar"),
    (CENTRAL, "net/bytebuddy/byte-buddy/1.15.10/byte-buddy-1.15.10.jar"),
    (CENTRAL, "org/yaml/snakeyaml/2.3/snakeyaml-2.3.jar"),
    (CENTRAL, "org/postgresql/postgresql/42.7.4/postgresql-42.7.4.jar"),
    (CENTRAL, "org/apache/logging/log4j/log4j-core/2.24.2/log4j-core-2.24.2.jar"),
    (CENTRAL, "com/google/dagger/dagger/2.52/dagger-2.52.jar"),
    (CENTRAL, "io/reactivex/rxjava3/rxjava/3.1.9/rxjava-3.1.9.jar"),
    (CENTRAL, "org/jetbrains/annotations/24.1.0/annotations-24.1.0.jar"),
    (GOOGLE, "androidx/core/core/1.13.1/core-1.13.1.aar"),
    (GOOGLE, "com/android/tools/build/gradle/8.5.0/gradle-8.5.0.jar"),
];

/// The HTTP status and the seconds the answer took.
fn fetch(url: &str, to: &Path) -> (String, f64) {
    let out = Command::new("curl")
        .args(["-s", "-m", "120", "--max-filesize", "100000000", "-w", "%{http_code} %{time_total}", "-o"])
        .arg(to)
        .arg(url)
        .output()
        .expect("curl");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (status, seconds) = text.split_once(' ').unwrap_or(("000", "0"));
    (status.into(), seconds.parse().unwrap_or(0.0))
}

fn verify(signature: &Signature, keys: &[Key], file: &Path) -> Result<(), Problem> {
    let mut verifier = Verifier::new(signature)?;
    let mut input = fs::File::open(file).unwrap();
    let mut piece = [0; 16 * 1024];
    loop {
        match input.read(&mut piece).unwrap() {
            0 => break verifier.finish(keys).map(drop),
            n => verifier.update(&piece[..n]),
        }
    }
}

fn word(result: Result<(), Problem>) -> String {
    result.map_or_else(|p| format!("{p:?}"), |()| "ok".into())
}

#[test]
#[ignore = "needs the network"]
fn real_artifacts() {
    let folder = std::env::var_os("PGP_DOWNLOADS").map_or_else(|| std::env::temp_dir().join("guardian-pgp-real"), Into::into);
    fs::create_dir_all(&folder).unwrap();
    let (mut rows, mut broken) = (Vec::new(), Vec::new());
    // Asking a server twice for one key would skew the times.
    let mut asked: HashMap<String, (String, f64, Vec<Key>)> = HashMap::new();
    for &(repository, path) in ARTIFACTS {
        let name = path.rsplit('/').next().unwrap();
        let (file, asc) = (folder.join(name), folder.join(format!("{name}.asc")));
        let statuses = (fetch(&format!("{repository}/{path}"), &file).0, fetch(&format!("{repository}/{path}.asc"), &asc).0);
        if statuses != ("200".into(), "200".into()) {
            rows.push(format!("| {name} | not downloaded {statuses:?} |"));
            continue;
        }
        for signature in Signature::parse(&fs::read(&asc).unwrap()).unwrap() {
            let (id, by) = match signature.issuer_fingerprint() {
                Some(f) => (f.to_string(), "by-fingerprint"),
                None => (signature.key_id().unwrap().to_string(), "by-keyid"),
            };
            let urls = [
                format!("https://keys.openpgp.org/vks/v1/{by}/{id}"),
                format!("https://keyserver.ubuntu.com/pks/lookup?op=get&options=mr&search=0x{id}"),
            ];
            let mut cells = Vec::new();
            let mut all = Vec::new();
            for (server, url) in ["openpgp", "ubuntu"].iter().zip(urls) {
                let (status, seconds, keys) = asked.entry(url.clone()).or_insert_with(|| {
                    let to = folder.join(format!("{id}.{server}.key"));
                    let _ = fs::remove_file(&to);
                    let (status, seconds) = fetch(&url, &to);
                    let keys = if status == "200" { Key::parse(&fs::read(&to).unwrap_or_default()) } else { Vec::new() };
                    (status, seconds, keys)
                });
                let found = if status == "200" { word(verify(&signature, keys, &file)) } else { format!("HTTP {status}") };
                cells.push(format!("{found} {:.0} ms", *seconds * 1000.0));
                all.extend(keys.clone());
            }
            let together = verify(&signature, &all, &file);
            if matches!(together, Err(Problem::Wrong | Problem::Unsupported(_))) {
                broken.push(name);
            }
            let bits = all.iter().find_map(|k| k.bits(&signature)).map_or_else(|| "?".into(), |b| b.to_string());
            let year = 1970 + signature.created().unwrap_or(0) / 31_556_952;
            // Whether it counts for someone who did not say that old signatures do.
            let old = all.iter().find_map(|k| k.old(&signature));
            let old = old.map_or_else(|| "current".into(), |w| format!("old: {w:?}"));
            rows.push(format!(
                "| {name} | {year} | {:?} {bits} | {:?} | {} | {} | {} | {old} |",
                signature.public_key_algorithm(),
                signature.hash_algorithm(),
                cells[0],
                cells[1],
                word(together),
            ));
        }
    }
    println!(
        "| artifact | signed | key | hash | keys.openpgp.org | keyserver.ubuntu.com | both | strength |\n|---|---|---|---|---|---|---|---|"
    );
    rows.iter().for_each(|row| println!("{row}"));
    assert!(broken.is_empty(), "signatures that should have been checked: {broken:?}");
}

//! Home folders made of files. Every secret here is invented.

use super::*;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use std::{fs, os::unix::fs::{PermissionsExt as _, symlink}};

/// Random-looking, so that no part of one turns up in ordinary words.
const A: &str = "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0Te";
const B: &str = "Vw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua";

fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn found(file: &str, text: &str) -> Vec<(String, Kind, usize)> {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), file, text);
    let report = scan(dir.path(), &[dir.path().join("work")]);
    assert!(report.unread.is_empty(), "{:?}", report.unread);
    report.findings.into_iter().map(|f| (f.key, f.kind, f.line)).collect()
}

fn keys(file: &str, text: &str) -> Vec<String> {
    found(file, text).into_iter().map(|f| f.0).collect()
}

/// A key file in the OpenSSH format, as far as the start of it goes.
fn openssh(cipher: &str) -> String {
    let mut bytes = b"openssh-key-v1\0".to_vec();
    bytes.extend(u32::try_from(cipher.len()).unwrap().to_be_bytes());
    bytes.extend(cipher.as_bytes());
    bytes.extend(A.repeat(3).bytes());
    let body = BASE64_STANDARD.encode(bytes);
    let lines: Vec<&str> = body.as_bytes().chunks(70).map(|c| std::str::from_utf8(c).unwrap()).collect();
    pem("OPENSSH ", &lines.join("\n"))
}

fn pem(sort: &str, body: &str) -> String {
    format!("-----BEGIN {sort}PRIVATE KEY-----\n{body}\n-----END {sort}PRIVATE KEY-----\n")
}

/// Every source with secrets in it, and the secrets.
fn everything() -> (Vec<(&'static str, String)>, Vec<String>) {
    let npm = format!("{}{A}", concat!("np", "m_"));
    let github = format!("{}{B}", concat!("gh", "p_"));
    let pypi = format!("{}{A}", concat!("py", "pi-"));
    let login = BASE64_STANDARD.encode(format!("me:{B}"));
    let ssh = openssh("none");
    let ssh_body: String = ssh.lines().nth(1).unwrap().into();
    let files = vec![
        (".npmrc", format!("//registry.npmjs.org/:_authToken={npm}\n//me:{B}@npm.example.org/:_password={A}\n_auth=\"{login}\"\n")),
        (".pypirc", format!("[pypi]\nusername = __token__\npassword = {pypi}\n[private]\npassword: {B}\n  {A}\n")),
        (".cargo/credentials.toml", format!("[registry]\ntoken = \"{A}\" # {B}\n[registries.mine]\ntoken = '{B}'\n")),
        (".cargo/credentials", format!("[registry]\ntoken = \"{B}\"\n")),
        (".gradle/gradle.properties", format!("mavenPassword={B}\nsigning.key={A}\\\n  {B}=\nservice.apiKey: {A}\n")),
        (".m2/settings.xml", format!("<settings><servers><server><id>central</id><password>{B}</password></server></servers></settings>\n")),
        (".netrc", format!("machine example.org login me password {A}\nmacdef init\npassword {B}\n\ndefault login me password {B}\n")),
        (".aws/credentials", format!("[default]\naws_access_key_id = {}\naws_secret_access_key = {A}\naws_session_token = {B}\n", concat!("AK", "IAEXAMPLEEXAMPLE"))),
        (".docker/config.json", format!("{{\"auths\": {{\n\"ghcr.io\": {{\"auth\": \"{login}\"}},\n\"https://index.docker.io/v1/\": {{\"identitytoken\": \"{A}\"}}}}}}\n")),
        (".config/gh/hosts.yml", format!("github.com:\n    users:\n        me:\n            oauth_token: {github}\n    oauth_token: {github}\n")),
        (".zshrc", format!("export GITHUB_TOKEN={github}\nexport {github}=1\nexport DB_PASSWORD='{B}' OTHER_SECRET=\"{A}\"\n")),
        (".ssh/id_ed25519", ssh),
        (".ssh/id_rsa", pem("RSA ", A)),
        ("work/app/.env", format!("API_KEY={A}\nDATABASE_URL=postgres://me:{B}@db.example.org/x\nPRIVATE_KEY=\"{}\"\n{}", pem("", &format!("{B}\n{A}=")), pem("", &format!("{B}=")))),
    ];
    let secrets = vec![A.into(), B.into(), npm, github, pypi, login, ssh_body];
    (files, secrets)
}

#[test]
fn no_secret_comes_out() {
    let (files, secrets) = everything();
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in &files {
        write(dir.path(), file, text);
    }
    // Broken and odd files must not be quoted either.
    write(dir.path(), "work/bad/.env", &format!("\0{A}"));
    write(dir.path(), "work/open/.env", &format!("TOKEN=\"{A}\n{B}"));
    let broken = tempfile::tempdir().unwrap();
    write(broken.path(), ".docker/config.json", &format!("{{\"auths\": \"{A}\", {B}"));
    write(broken.path(), ".npmrc", &A.repeat(40_000));
    let reports = [scan(dir.path(), &[dir.path().join("work")]), scan(broken.path(), &[])];
    assert_eq!(reports[0].unread.len(), 1, "{:?}", reports[0].unread);
    assert_eq!(reports[1].unread.len(), 2, "{:?}", reports[1].unread);
    for source in ALL {
        assert!(reports[0].findings.iter().any(|f| f.source == source.id()), "nothing from {}", source.id());
    }
    let mut out = String::new();
    for report in &reports {
        out += &format!("{report:?}{}", serde_json::to_string(report).unwrap());
        for finding in &report.findings {
            let plan = plan(finding);
            out += &format!("{plan:?}{}", serde_json::to_string(&plan).unwrap());
        }
    }
    let public = [concat!("np", "m_"), concat!("gh", "p_"), concat!("py", "pi-")];
    for secret in &secrets {
        let secret = public.iter().find_map(|p| secret.strip_prefix(p)).unwrap_or(secret);
        for part in secret.as_bytes().windows(6) {
            let part = std::str::from_utf8(part).unwrap();
            assert!(!out.contains(part), "a part of a secret is in the output: {part}");
        }
    }
}

#[test]
fn cut_off_files_do_not_panic() {
    for (_, text) in everything().0 {
        let text = format!("é€{text}é");
        for (end, _) in text.char_indices() {
            for source in ALL {
                let _ = source.find(&text[..end]);
                let _ = source.find(&text[end..]);
            }
        }
    }
}

#[test]
fn finds_each_secret() {
    let (files, _) = everything();
    let expected: &[(&str, &[&str])] = &[
        (".npmrc", &["//registry.npmjs.org/:_authToken", "//npm.example.org/:_password", "_auth"]),
        (".pypirc", &["pypi.password", "private.password"]),
        (".cargo/credentials.toml", &["registry.token", "registries.mine.token"]),
        (".cargo/credentials", &["registry.token"]),
        (".gradle/gradle.properties", &["mavenPassword", "signing.key", "service.apiKey"]),
        (".m2/settings.xml", &["server.central.password"]),
        (".netrc", &["example.org.password", "default.password"]),
        (".aws/credentials", &["default.aws_secret_access_key", "default.aws_session_token"]),
        (".docker/config.json", &["auths.ghcr.io.auth", "auths.https://index.docker.io/v1/.identitytoken"]),
        (".config/gh/hosts.yml", &["github.com.users.me.oauth_token", "github.com.oauth_token"]),
        (".zshrc", &["GITHUB_TOKEN", "DB_PASSWORD", "OTHER_SECRET"]),
        (".ssh/id_ed25519", &["private key"]),
        (".ssh/id_rsa", &["private key"]),
        ("work/app/.env", &["API_KEY", "DATABASE_URL", "PRIVATE_KEY"]),
    ];
    assert_eq!(files.len(), expected.len());
    for ((file, text), (wanted_file, wanted)) in files.iter().zip(expected) {
        assert_eq!(file, wanted_file);
        let mut got = keys(file, text);
        let mut wanted = wanted.to_vec();
        got.sort();
        wanted.sort_unstable();
        assert_eq!(got, wanted, "{file}");
    }
    let pgp = format!("signingKey=-----BEGIN PGP {0} KEY BLOCK-----\\n{A}", "PRIVATE");
    assert_eq!(found(".gradle/gradle.properties", &pgp)[0].1, Kind::Secret);
    assert_eq!(found(".netrc", "# password x9\nmachine a.org\n  login password\n  password Zk3q9\n"), [("a.org.password".into(), Kind::Password, 4)]);
    assert_eq!(found(".m2/settings.xml", "<!-- <password>Zk3q9</password>\n-->\n<proxy>\n<password>Zk3q9</password>\n<id>out</id>\n</proxy>"), [("proxy.out.password".into(), Kind::Password, 4)]);
    assert_eq!(found(".docker/config.json", "{\n \"auths\": {\n  \"a.io\": {\n   \"auth\": \"Zk3q9\"\n  }\n }\n}")[0].2, 4);
}

#[test]
fn passes_over_what_is_no_secret() {
    let none: &[(&str, &str)] = &[
        (".npmrc", "//registry.npmjs.org/:_authToken=${NPM_TOKEN}\n# _auth=Zk3q9\n; _password=Zk3q9\nregistry=https://example.org\n_authToken=\n_auth=changeme"),
        (".pypirc", "[pypi]\npassword = <your token>\n#password = Zk3q9"),
        (".cargo/credentials.toml", "[registry]\ntoken = \"\"\n# token = \"Zk3q9\"\nsecret-key = \"op://Private/x/password\""),
        (".gradle/gradle.properties", "signing.keyId=0A1B2C3D\nsigning.secretKeyRingFile=/x/ring.gpg\norg.gradle.jvmargs=-Xmx2g\nmavenPassword=\n! token=Zk3q9\ncache.key=true"),
        (".m2/settings.xml", "<password>{COQLCE6DU6GtcS5P=}</password><password>${env.PW}</password><privateKey>/x</privateKey><passphrase></passphrase>"),
        (".aws/credentials", "[default]\n# aws_secret_access_key = Zk3q9\naws_access_key_id = Zk3q9\naws_secret_access_key = xxxxxxxx"),
        (".docker/config.json", "{\"auths\": {\"ghcr.io\": {}}, \"credsStore\": \"osxkeychain\"}"),
        (".config/gh/hosts.yml", "github.com:\n    git_protocol: ssh\n    # oauth_token: Zk3q9\n"),
        (".zshrc", "export PATH=\"$HOME/bin:$PATH\"\nexport TOKEN=$OTHER\nexport API_TOKEN=\"$(cat ~/x)\"\nexport A_SECRET=\"pre-$B\"\nexport C_TOKEN=`x`\n# export D_TOKEN=Zk3q9\nMY_TOKEN=Zk3q9\nexport KEY_FILE=/x\nexport SSH_AUTH_SOCK=/tmp/s\nexport TOKEN_URL=https://example.org\nexport E_KEY=pass://a/b/c\nexport MAX_KEY=10\nexport F_TOKEN=your-token-here"),
        (".ssh/config", "Host *\n  # -----BEGIN PRIVATE KEY-----\n"),
        (".ssh/id_ed25519.pub", "ssh-ed25519 AAAA me"),
        ("work/.env", "PASSWORD=\nAPI_KEY=${KEY}\nTOKEN=op://a/b/c # Zk3q9\nDATABASE_URL=postgres://postgres:postgres@localhost/x\nOTHER_URL=postgres://me:${PW}@h/x\nDEBUG=true\nNAME=Zk3q9"),
    ];
    for (file, text) in none {
        assert_eq!(keys(file, text), Vec::<String>::new(), "{file}");
    }
    assert_eq!(keys(".ssh/a", &openssh("aes256-ctr")), Vec::<String>::new());
    assert_eq!(keys(".ssh/b", &pem("ENCRYPTED ", A)), Vec::<String>::new());
    assert_eq!(keys(".ssh/c", &pem("RSA ", &format!("Proc-Type: 4,ENCRYPTED\n\n{A}"))), Vec::<String>::new());
    assert_eq!(keys(".ssh/d", &pem("", A)), ["private key"]);
}

#[test]
fn walks_project_folders() {
    let (home, project, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let text = format!("API_KEY={A}");
    for file in [".env", ".env.local", "a/b/.env.production"] {
        write(project.path(), file, &text);
    }
    for file in [".env.example", ".env.local.sample", ".env.template", ".envrc", "node_modules/x/.env", "target/.env", "build/.env", ".git/.env", ".venv/.env", "1/2/3/4/5/6/7/.env"] {
        write(project.path(), file, &text);
    }
    write(outside.path(), ".env", &text);
    symlink(outside.path(), project.path().join("linked")).unwrap();
    symlink(outside.path().join(".env"), project.path().join(".env.linked")).unwrap();
    let folders = [project.path().into(), project.path().join("a"), project.path().join("gone")];
    let report = scan(home.path(), &folders);
    assert!(report.unread.is_empty(), "{:?}", report.unread);
    let files: Vec<_> = report.findings.iter().map(|f| f.file.strip_prefix(project.path()).unwrap().to_str().unwrap()).collect();
    assert_eq!(files, [".env", ".env.local", "a/b/.env.production"]);
}

#[test]
fn keeps_ids_and_tells_who_can_read() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".zshrc", &format!("export A_TOKEN={A}\nexport A_TOKEN={B}\n"));
    let first = scan(home.path(), &[]).findings;
    assert!(first[0].id != first[1].id && !first[0].others_can_read && first[0].severity == Severity::High);
    // Another secret, on another line.
    write(home.path(), ".zshrc", &format!("\nexport A_TOKEN={B}\nexport A_TOKEN={A}\n"));
    fs::set_permissions(home.path().join(".zshrc"), fs::Permissions::from_mode(0o644)).unwrap();
    let second = scan(home.path(), &[]).findings;
    assert_eq!((&first[0].id, &first[1].id), (&second[0].id, &second[1].id));
    assert!(second[0].others_can_read && second[0].severity == Severity::Critical);
    assert!(plan(&second[0]).protonpass[1].copy.as_deref().unwrap().starts_with("chmod 600 '"));
}

#[test]
fn shows_only_the_public_start() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".zshrc", &format!("export A_TOKEN={}{A}\nexport B_TOKEN={A}\nexport C_PASSWORD={}ab\n", concat!("github", "_pat_"), concat!("gh", "p_")));
    let hints: Vec<_> = scan(home.path(), &[]).findings.into_iter().map(|f| f.hint).collect();
    assert_eq!(hints, [concat!("github", "_pat_…"), "…", "…"]);
}

#[test]
fn every_plan_ends_with_replacing_the_secret() {
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in everything().0 {
        write(dir.path(), file, &text);
    }
    for finding in scan(dir.path(), &[dir.path().join("work")]).findings {
        let plan = plan(&finding);
        for steps in [&plan.onepassword, &plan.protonpass] {
            assert!(steps.len() > 3 && steps[0].text.contains("chat with an agent"), "{}", finding.source);
            assert!(steps.last().unwrap().text.starts_with("Replace the secret"), "{}", finding.source);
        }
    }
}

#[test]
fn keeps_what_files_say_out_of_commands() {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), ".docker/config.json", "{\"auths\": {\"x; rm -rf ~\": {\"auth\": \"Zk3q9\"}}}");
    write(home.path(), ".cargo/credentials", "[registries.$(id)]\ntoken = \"Zk3q9\"");
    write(home.path(), ".config/gh/hosts.yml", "a.org`id`:\n  oauth_token: Zk3q9");
    let findings = scan(home.path(), &[]).findings;
    assert_eq!(findings.len(), 3);
    for finding in findings {
        let plan = plan(&finding);
        let copied: String = plan.onepassword.iter().chain(&plan.protonpass).filter_map(|s| s.copy.clone()).collect();
        assert!(!copied.contains("rm -rf") && !copied.contains("$(") && !copied.contains('`'), "{copied}");
    }
}

#[test]
fn secrets_to_recognise_again_are_only_the_telling_ones() {
    let (home, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(home.path(), ".netrc", &format!("machine example.org login me password {A}\nmachine other login me password secretsecretsecret\n"));
    write(home.path(), ".ssh/id_rsa", &pem("RSA ", A));
    write(project.path(), ".env", &format!("DB_PASSWORD={B}\nSHORT_TOKEN=a1b2c3\nAPI_SECRET=lowercaseonlywords\n"));
    write(project.path(), ".env.example", &format!("OTHER_PASSWORD={A}{B}\n"));
    write(project.path(), "deeper/.env", &format!("OTHER_PASSWORD={A}{B}\n"));
    assert_eq!(known(home.path(), project.path()), [A, B]);
}

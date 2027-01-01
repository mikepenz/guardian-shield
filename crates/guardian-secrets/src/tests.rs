//! Home folders made of files. Every secret here is invented.

use super::*;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
};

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
    let github = format!("{}{B}x7Q", concat!("gh", "p_"));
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
        (
            ".m2/settings.xml",
            format!("<settings><servers><server><id>central</id><password>{B}</password></server></servers></settings>\n"),
        ),
        (".netrc", format!("machine example.org login me password {A}\nmacdef init\npassword {B}\n\ndefault login me password {B}\n")),
        (
            ".aws/credentials",
            format!(
                "[default]\naws_access_key_id = {}\naws_secret_access_key = {A}\naws_session_token = {B}\n",
                concat!("AK", "IAEXAMPLEEXAMPLE")
            ),
        ),
        (
            ".docker/config.json",
            format!(
                "{{\"auths\": {{\n\"ghcr.io\": {{\"auth\": \"{login}\"}},\n\"https://index.docker.io/v1/\": {{\"identitytoken\": \"{A}\"}}}}}}\n"
            ),
        ),
        (
            ".config/gh/hosts.yml",
            format!("github.com:\n    users:\n        me:\n            oauth_token: {github}\n    oauth_token: {github}\n"),
        ),
        (".zshrc", format!("export GITHUB_TOKEN={github}\nexport {github}=1\nexport DB_PASSWORD='{B}' OTHER_SECRET=\"{A}\"\n")),
        (".ssh/id_ed25519", ssh),
        (".ssh/id_rsa", pem("RSA ", A)),
        (
            "work/app/.env",
            format!(
                "API_KEY={A}\nDATABASE_URL=postgres://me:{B}@db.example.org/x\nPRIVATE_KEY=\"{}\"\n{}",
                pem("", &format!("{B}\n{A}=")),
                pem("", &format!("{B}="))
            ),
        ),
        (".yarnrc.yml", format!("npmAuthToken: \"{A}\"\nnpmAuthIdent: me:{B}\n")),
        (".bunfig.toml", format!("[install]\ntoken = \"{A}\"\n")),
        (".config/pip/pip.conf", format!("[global]\nindex-url = https://me:{B}@pip.example.org/simple\n")),
        (".local/share/uv/credentials/credentials.toml", format!("[[credential]]\nservice = \"a.io\"\npassword = \"{A}\"\n")),
        (
            ".gradle/init.d/repo.gradle",
            format!("allprojects {{ repositories {{ maven {{ credentials {{\n  password = \"{B}\"\n}} }} }} }}\n"),
        ),
        ("work/app/keystore.properties", format!("storeFile=release.jks\nstorePassword={B}\nkeyPassword=android\nkeyAlias={A}\n")),
        ("work/app/auth.json", format!("{{\"http-basic\": {{\"a.io\": {{\"username\": \"me\", \"password\": \"{A}\"}}}}}}\n")),
        (".git-credentials", format!("https://me:{B}@git.example.org\n")),
        ("work/app/.git/config", format!("[remote \"origin\"]\n\turl = https://me:{github}@github.com/me/app.git\n")),
        (
            ".config/gcloud/application_default_credentials.json",
            format!("{{\n \"client_secret\": \"{A}\",\n \"refresh_token\": \"{B}\"\n}}\n"),
        ),
        (".azure/service_principal_entries.json", format!("[{{\"client_secret\": \"{A}\"}}]\n").replacen('[', "{\"all\": [", 1) + "}"),
        (".kube/config", format!("users:\n- name: me\n  user:\n    token: {A}\n")),
        ("work/app/prod.tfvars", format!("db_password = \"{B}\"\n")),
        (".pgpass", format!("# a comment\ndb.example.org:5432:app:me:{A}\n")),
        (".my.cnf", format!("[client]\nuser=me\npassword={B}\n")),
        (
            ".claude.json",
            format!(
                "{{\n  // servers\n  \"mcpServers\": {{\"x\": {{\"env\": {{\"API_TOKEN\": \"{A}\"}}, \"headers\": {{\"Authorization\": \"Bearer {B}\"}}}}}}\n}}\n"
            ),
        ),
        (".zsh_history", format!(": 1700000000:0;curl -H 'Authorization: Bearer {github}' x\n: 1700000001:0;export X={github}\n")),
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
            read_any(&text[..end]);
            read_any(&text[end..]);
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
        (".yarnrc.yml", &["npmAuthToken", "npmAuthIdent"]),
        (".bunfig.toml", &["token"]),
        (".config/pip/pip.conf", &["index-url"]),
        (".local/share/uv/credentials/credentials.toml", &["password"]),
        (".gradle/init.d/repo.gradle", &["password"]),
        ("work/app/keystore.properties", &["storePassword"]),
        ("work/app/auth.json", &["password"]),
        (".git-credentials", &["git.example.org.password"]),
        ("work/app/.git/config", &["github.com.password"]),
        (".config/gcloud/application_default_credentials.json", &["refresh_token"]),
        (".azure/service_principal_entries.json", &["client_secret"]),
        (".kube/config", &["token"]),
        ("work/app/prod.tfvars", &["db_password"]),
        (".pgpass", &["db.example.org.password"]),
        (".my.cnf", &["password"]),
        (".claude.json", &["API_TOKEN", "Authorization"]),
        (".zsh_history", &["GitHub token"]),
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
    assert_eq!(
        found(".netrc", "# password x9\nmachine a.org\n  login password\n  password Zk3q9\n"),
        [("a.org.password".into(), Kind::Password, 4)]
    );
    assert_eq!(
        found(".m2/settings.xml", "<!-- <password>Zk3q9</password>\n-->\n<proxy>\n<password>Zk3q9</password>\n<id>out</id>\n</proxy>"),
        [("proxy.out.password".into(), Kind::Password, 4)]
    );
    assert_eq!(found(".docker/config.json", "{\n \"auths\": {\n  \"a.io\": {\n   \"auth\": \"Zk3q9\"\n  }\n }\n}")[0].2, 4);
}

#[test]
fn passes_over_what_is_no_secret() {
    let none: &[(&str, &str)] = &[
        (
            ".npmrc",
            "//registry.npmjs.org/:_authToken=${NPM_TOKEN}\n# _auth=Zk3q9\n; _password=Zk3q9\nregistry=https://example.org\n_authToken=\n_auth=changeme",
        ),
        (".pypirc", "[pypi]\npassword = <your token>\n#password = Zk3q9"),
        (".cargo/credentials.toml", "[registry]\ntoken = \"\"\n# token = \"Zk3q9\"\nsecret-key = \"op://Private/x/password\""),
        (
            ".gradle/gradle.properties",
            "signing.keyId=0A1B2C3D\nsigning.secretKeyRingFile=/x/ring.gpg\norg.gradle.jvmargs=-Xmx2g\nmavenPassword=\n! token=Zk3q9\ncache.key=true",
        ),
        (
            ".m2/settings.xml",
            "<password>{COQLCE6DU6GtcS5P=}</password><password>${env.PW}</password><privateKey>/x</privateKey><passphrase></passphrase>",
        ),
        (".aws/credentials", "[default]\n# aws_secret_access_key = Zk3q9\naws_access_key_id = Zk3q9\naws_secret_access_key = xxxxxxxx"),
        (".docker/config.json", "{\"auths\": {\"ghcr.io\": {}}, \"credsStore\": \"osxkeychain\"}"),
        (".config/gh/hosts.yml", "github.com:\n    git_protocol: ssh\n    # oauth_token: Zk3q9\n"),
        (
            ".zshrc",
            "export PATH=\"$HOME/bin:$PATH\"\nexport TOKEN=$OTHER\nexport API_TOKEN=\"$(cat ~/x)\"\nexport A_SECRET=\"pre-$B\"\nexport C_TOKEN=`x`\n# export D_TOKEN=Zk3q9\nexport KEY_FILE=/x\nexport SSH_AUTH_SOCK=/tmp/s\nexport TOKEN_URL=https://example.org\nexport E_KEY=pass://a/b/c\nexport MAX_KEY=10\nexport F_TOKEN=your-token-here\nlocal key=up\nset -e G_TOKEN Zk3q9\nset -gx H_TOKEN (cat x)\nexport RESTIC_PASSWORD_COMMAND=\"op read x\"",
        ),
        (".ssh/config", "Host *\n  # -----BEGIN PRIVATE KEY-----\n"),
        (".ssh/id_ed25519.pub", "ssh-ed25519 AAAA me"),
        (
            "work/.env",
            "PASSWORD=\nAPI_KEY=${KEY}\nTOKEN=op://a/b/c # Zk3q9\nDATABASE_URL=postgres://postgres:postgres@localhost/x\nOTHER_URL=postgres://me:${PW}@h/x\nDEBUG=true\nNAME=Zk3q9",
        ),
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
    for file in [".env", ".env.local", ".envrc", "a/b/.env.production"] {
        write(project.path(), file, &text);
    }
    for file in [
        ".env.example",
        ".env.local.sample",
        ".env.template",
        "node_modules/x/.env",
        "target/.env",
        "build/.env",
        ".git/.env",
        ".venv/.env",
        "1/2/3/4/5/6/7/.env",
    ] {
        write(project.path(), file, &text);
    }
    write(outside.path(), ".env", &text);
    symlink(outside.path(), project.path().join("linked")).unwrap();
    symlink(outside.path().join(".env"), project.path().join(".env.linked")).unwrap();
    let folders = [project.path().into(), project.path().join("a"), project.path().join("gone")];
    let report = scan(home.path(), &folders);
    assert!(report.unread.is_empty(), "{:?}", report.unread);
    let files: Vec<_> = report.findings.iter().map(|f| f.file.strip_prefix(project.path()).unwrap().to_str().unwrap()).collect();
    assert_eq!(files, [".env", ".env.local", ".envrc", "a/b/.env.production"]);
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
    write(
        home.path(),
        ".zshrc",
        &format!("export A_TOKEN={}{A}\nexport B_TOKEN={A}\nexport C_PASSWORD={}ab\n", concat!("github", "_pat_"), concat!("gh", "p_")),
    );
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
fn steps_that_end_access_are_marked() {
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in everything().0 {
        write(dir.path(), file, &text);
    }
    write(dir.path(), ".config/gh/hosts.yml", &format!("github.com:\n    oauth_token: {}\n", github_token()));
    write(dir.path(), ".config/gcloud/application_default_credentials.json", &format!("{{\"refresh_token\": \"{B}\"}}"));
    let mut seen = std::collections::BTreeSet::new();
    for finding in scan(dir.path(), &[dir.path().join("work")]).findings {
        let plan = plan(&finding);
        for steps in [&plan.onepassword, &plan.protonpass] {
            assert!(steps.last().unwrap().ends_access, "{}", finding.source);
            for step in steps {
                let command = step.copy.as_deref().unwrap_or_default();
                if command.split_whitespace().any(|word| word == "logout" || word == "revoke") {
                    assert!(step.ends_access, "{}: {command}", finding.source);
                    seen.insert(command.split_whitespace().next().unwrap().to_owned());
                }
                // Signing out of `gh` would revoke, which is left to the last step.
                assert!(!command.starts_with("gh auth logout") || command.ends_with("--no-revoke"), "{command}");
            }
        }
    }
    assert!(["gh", "gcloud", "docker", "cargo"].iter().all(|tool| seen.contains(*tool)), "{seen:?}");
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

/// Made of parts, so that this file holds no token.
fn github_token() -> String {
    format!("{}{A}w4M", concat!("gh", "p_"))
}

#[test]
fn a_token_is_found_wherever_it_stands() {
    let token = github_token();
    for (file, text) in [
        (".zshrc", format!("alias x='curl -H \"Authorization: Bearer {token}\"'\n")),
        (".zshrc", format!("# old: {token}\n")),
        (".zshrc", format!("MY={token}\n")),
        (".config/fish/config.fish", format!("set -gx GH {token}\n")),
        (".config/fish/conf.d/a.fish", format!("set -gx API_TOKEN {token}\n")),
        (".zsh_sessions/1.history", format!("echo {token}\n")),
        (".cache/huggingface/token", format!("{token}\n")),
        (".aws/config", format!("[profile dev]\ncredential_process = x {token}\n")),
        (".gradle/gradle.properties", format!("org.gradle.jvmargs=-Dx={token}\n")),
        ("work/app/.vscode/mcp.json", format!("{{ \"servers\": {{ \"x\": {{ \"args\": [\"--key\", \"{token}\"] }} }} }}\n")),
    ] {
        assert_eq!(found(file, &text).len(), 1, "{file}: {text}");
    }
    assert_eq!(keys(".zshrc", &format!("export GH_TOKEN={token}\nalias x='y {token}'\n")), ["GH_TOKEN"], "told once");
    assert_eq!(found(".zshrc", &format!("\n\nalias x='y {token}'\n")), [("GitHub token".into(), Kind::Token, 3)]);
}

#[test]
fn a_key_with_a_passphrase_stays_untold_wherever_it_is() {
    for text in [openssh("aes256-ctr"), pem("ENCRYPTED ", &A.repeat(3)), pem("RSA ", &format!("Proc-Type: 4,ENCRYPTED\n\n{}", A.repeat(3)))]
    {
        assert_eq!(keys(".ssh/id", &text), Vec::<String>::new(), "{text}");
        assert_eq!(keys(".zshrc", &text), Vec::<String>::new(), "{text}");
    }
    assert_eq!(found(".zshrc", &pem("", &A.repeat(3)))[0].1, Kind::PrivateKey);
    // A key in a value that runs over lines is one finding.
    assert_eq!(keys("work/.env", &format!("SIGN=\"\n{}\"\n", pem("", &A.repeat(3)))).len(), 1);
}

#[test]
fn follows_the_files_that_a_shell_loads() {
    let (home, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(outside.path(), "far", &format!("export FAR_TOKEN={A}\n"));
    write(
        home.path(),
        ".zshrc",
        &format!(
            "source ~/.secrets\n[ -f \"$HOME/.more\" ] && . \"$HOME/.more\"\nsource $ZSH/x.sh\nsource ~/../far\n. {}/far\n# source ~/.not\n",
            outside.path().display()
        ),
    );
    write(home.path(), ".secrets", &format!("source ${{HOME}}/.deeper\nexport A_TOKEN={A}\n"));
    // Loading in a circle ends.
    write(home.path(), ".deeper", &format!("source ~/.zshrc\nsource ~/.secrets\nexport B_TOKEN={B}\n"));
    write(home.path(), ".more", &format!("export C_TOKEN={A}\n"));
    write(home.path(), ".not", &format!("export D_TOKEN={A}\n"));
    let mut keys: Vec<_> = scan(home.path(), &[]).findings.into_iter().map(|f| f.key).collect();
    keys.sort();
    assert_eq!(keys, ["A_TOKEN", "B_TOKEN", "C_TOKEN"]);
}

#[test]
fn settings_of_tools_are_not_full_of_false_alarms() {
    for (file, text) in [
        (
            ".claude.json",
            r#"{"key": "ctrl+s9", "publicKey": "Zk3q9abc", "kms_key": "arn:aws:x1", "apiKeyHelper": "/bin/h1", "token": "${T}", "secret": "a long sentence 1"}"#,
        ),
        ("work/auth.json", r#"{"password": "These credentials do not match our records."}"#),
        ("work/local.properties", "sdk.dir=/Users/me/Library/Android/sdk\n"),
        ("work/keystore.properties", "storePassword=android\nkeyPassword=android\n"),
        (".kube/config", "clusters:\n- cluster:\n    certificate-authority-data: LS0tQUJD\n    server: https://a.io\n"),
        (".gitconfig", "[user]\n email = me@a.io\n[url \"ssh://git@github.com/\"]\n insteadOf = https://github.com/\n"),
        (".yarnrc.yml", "npmAuthToken: \"${NPM_TOKEN}\"\nnpmAlwaysAuth: true\n"),
    ] {
        assert_eq!(keys(file, text), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn a_secret_without_a_name_gets_steps_of_its_own() {
    let (home, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(home.path(), ".zsh_history", &format!("echo {}\n", github_token()));
    write(project.path(), "gradle.properties", &format!("org.gradle.jvmargs=-Dx={}\n", github_token()));
    let findings = scan(home.path(), &[project.path().into()]).findings;
    let said = |source: &str| {
        let finding = findings.iter().find(|f| f.source == source).unwrap();
        plan(finding).protonpass.iter().map(|s| format!("{} {}\n", s.text, s.copy.as_deref().unwrap_or_default())).collect::<String>()
    };
    assert!(said("history").contains("HIST_IGNORE_SPACE") && !said("history").contains("git -C"));
    assert!(said("gradle").contains("Take it out of line 1") && said("gradle").contains("git -C '"), "{}", said("gradle"));
}

#[test]
fn two_projects_do_not_share_an_item() {
    let (home, projects) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for project in ["one", "two"] {
        write(projects.path(), &format!("{project}/keystore.properties"), &format!("storePassword={A}\n"));
        write(projects.path(), &format!("{project}/.npmrc"), &format!("//registry.npmjs.org/:_authToken={A}\n"));
    }
    let findings = scan(home.path(), &[projects.path().into()]).findings;
    let items: std::collections::HashSet<_> =
        findings.iter().filter_map(|f| plan(f).protonpass.into_iter().find(|s| s.text.contains("login item"))).map(|s| s.text).collect();
    assert_eq!((findings.len(), items.len()), (4, 4), "{items:?}");
}

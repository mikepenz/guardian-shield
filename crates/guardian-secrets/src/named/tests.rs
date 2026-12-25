//! Every value here is made up, and put together from parts so that nothing in this file looks like a secret.

use super::*;

/// Looks like a password: letters, digits and a sign.
fn password() -> String {
    ["Zq7", "!mPx", "2vK"].concat()
}

/// Looks like a token: letters and digits in no order.
fn token() -> String {
    ["9fQ2kd", "L7pX0a", "Vb3TmR"].concat()
}

fn found<'a>(path: &str, text: &'a str) -> Vec<(&'a str, bool)> {
    find(path, text).into_iter().map(|n| (n.name, n.password)).collect()
}

#[test]
fn finds_values_by_their_name() {
    let (p, t) = (password(), token());
    for (path, text, name, is_password) in [
        ("src/db.py", format!("password = \"{p}\""), "password", true),
        ("src/db.py", format!("connect(user=\"a\", password='{p}')"), "password", true),
        ("src/Db.kt", format!("val dbPassword: String = \"{p}\""), "dbPassword", true),
        ("src/a.rs", format!("const API_TOKEN: &'static str = \"{t}\";"), "API_TOKEN", false),
        ("src/a.go", format!("clientSecret := \"{t}\""), "clientSecret", false),
        ("src/a.php", format!("$config['password'] = '{p}';"), "password", true),
        ("src/a.rb", format!(":password => \"{p}\""), "password", true),
        ("src/a.js", format!("headers = {{ \"x-api-key\": `{t}` }}"), "x-api-key", false),
        ("src/a.c", format!("static char *passwd = \"{p}\";"), "passwd", true),
        ("a/web.xml", format!("  <password>{p}</password>"), "password", true),
        ("a/config.json", format!("{{\"privateKey\": \"{t}\"}}"), "privateKey", false),
        (".env", format!("DB_PASS={p}"), "DB_PASS", true),
        ("deploy/prod.env", format!("export MYSQL_PWD={p} # the database"), "MYSQL_PWD", true),
        ("app.properties", format!("spring.datasource.password={p}"), "spring.datasource.password", true),
        ("a/app.yml", format!("  access_key: {t}"), "access_key", false),
        ("a/settings.ini", format!("Passphrase = {p}"), "Passphrase", true),
        ("a/.env.local", format!("credential={t}"), "credential", false),
        ("a/.env", format!("DB_PASSWORD={}", ["Summer", "_2024"].concat()), "DB_PASSWORD", true),
    ] {
        assert_eq!(found(path, &text), [(name, is_password)], "{path}: {text}");
        let named = &find(path, &text)[0];
        assert!([&p, &t, &["Summer", "_2024"].concat()].contains(&&text[named.value.clone()].to_owned()), "{text}");
    }
}

#[test]
fn leaves_alone_what_is_no_secret() {
    let (p, t) = (password(), token());
    for (path, text) in [
        // Without quotes it counts in settings only.
        ("src/a.py", format!("password = {p}")),
        ("a.yml", "password: ${DB_PASSWORD}".into()),
        ("a.yml", "password: {{ vault_password }}".into()),
        ("a.yml", "password: !vault |".into()),
        ("a.env", "PASSWORD=$(cat /run/pw1)".into()),
        ("a.env", "PASSWORD=<your password 1>".into()),
        ("a.py", "password = \"changeme123\"".into()),
        ("a.py", "password = \"Password123!\"".into()),
        ("a.py", "password = \"your-password-1\"".into()),
        ("a.py", "password = \"Enter your password!\"".into()),
        ("a.py", "password = \"correct-horse\"".into()),
        ("a.py", "password = \"ab1!\"".into()),
        ("a.py", "password = \"/etc/app/pw.d/1\"".into()),
        ("a.py", "password = \"https://a.test/reset?x=1\"".into()),
        ("a.py", "password = \"input[type=password]\"".into()),
        ("a.py", "password = \"@string/pw_1\"".into()),
        ("a.py", "password = \"Kennwort*:\"".into()),
        ("a.py", format!("if password == \"{p}\":")),
        ("a.js", "token = \"my-secret-token-2\"".into()),
        ("a.js", "token = \"oauth2.client.v2\"".into()),
        ("a.js", "token = \"accessToken2\"".into()),
        ("a.js", "token = \"abc123\"".into()),
        ("a.js", "secret = \"not-a-secret!\"".into()),
        // The name says it is something else.
        ("a.js", format!("password_field = \"{p}\"")),
        ("a.js", format!("token_type = \"{t}\"")),
        ("a.js", format!("secretName: \"{t}\"")),
        ("a.js", format!("tokenizer = \"{t}\"")),
        ("a.js", format!("max_tokens = \"{t}\"")),
        ("a.js", format!("token_url = \"{t}\"")),
        ("a.js", format!("password_hash = \"{t}\"")),
        ("a.js", format!("public_token = \"{t}\"")),
        ("a.js", format!("nextPageToken: \"{t}\"")),
        ("a.sh", format!("OLDPWD=\"{t}\"")),
        ("a.js", format!("x = \"{t}\" // the token")),
        // A file that is passed over.
        ("Cargo.lock", format!("password = \"{p}\"")),
        ("web/app.min.js", format!("password=\"{p}\"")),
        ("src/test/resources/app.properties", format!("password={p}")),
        ("app/src/androidTest/a.kt", format!("password = \"{p}\"")),
        ("src/LoginTest.java", format!("password = \"{p}\"")),
        ("src/login.spec.ts", format!("password = \"{p}\"")),
        ("config.example.yml", format!("password: {p}")),
        (".env.example", format!("PASSWORD={p}")),
        ("res/locales/de.json", format!("\"password\": \"{p}\"")),
        ("node_modules/a/index.js", format!("password = \"{p}\"")),
        // A minified line.
        ("a.js", format!("{}password=\"{p}\"", "a();".repeat(400))),
    ] {
        assert_eq!(found(path, &text), [], "{path}: {text}");
    }
}

#[test]
fn a_name_is_never_part_of_the_value() {
    let text = format!("password = \"{}-token={}\"", password(), token());
    assert_eq!(found("a.py", &text), [("password", true)]);
    for (end, _) in format!("é\"<{text}>é").char_indices() {
        find("a.yml", &format!("é\"<{text}>é")[..end]);
    }
}

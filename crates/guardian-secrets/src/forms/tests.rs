//! Every token here is made up, and built from parts so that nothing in this file looks like one.

use super::*;

/// Random-looking letters and digits.
const RANDOM: &str = "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5UaQz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua";

fn made(prefix: &str, length: usize) -> String {
    format!("{prefix}{}", &RANDOM[..length])
}

fn found(text: &str) -> Vec<(&'static str, bool)> {
    find(text).into_iter().map(|m| (m.kind, m.sure)).collect()
}

/// A published example with a right checksum. The token itself was never real.
fn checked() -> String {
    format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17")
}

#[test]
fn the_checksum_tells_a_token_from_text_that_looks_alike() {
    assert_eq!(found(&format!("token = \"{}\"", checked())), [("GitHub token", true)]);
    let npm = checked().replacen(concat!("gh", "p_"), concat!("np", "m_"), 1);
    assert_eq!(found(&npm), [("npm token", true)]);
    let mut wrong = checked();
    wrong.replace_range(10..11, "a");
    assert_eq!(found(&wrong), [("GitHub token", false)], "only worth a warning");
    assert_eq!(find(&checked())[0].hint(), format!("{}…Lq17", concat!("gh", "p_")));
}

#[test]
fn every_issuer_is_known() {
    for (kind, token) in [
        ("GitHub token", made(concat!("github", "_pat_"), 82)),
        ("GitHub token", format!("{}{}.{}.{}", concat!("gh", "s_"), &RANDOM[..40], &RANDOM[40..90], &RANDOM[90..130])),
        ("GitLab token", made(concat!("gl", "pat-"), 20)),
        ("PyPI token", made(concat!("py", "pi-AgE"), 90)),
        ("crates.io token", made(concat!("ci", "o"), 32)),
        ("Slack token", format!("{}123456789012-123456789012-{}", concat!("xo", "xb-"), &RANDOM[..24])),
        ("Slack webhook", format!("https://{}{}/B{}/{}", concat!("hooks.slack", ".com/services/T"), &RANDOM[..10], &RANDOM[10..20], &RANDOM[20..44])),
        ("Stripe key", made(concat!("sk", "_live_"), 40)),
        ("AWS access key", format!("{}{}", concat!("AK", "IA"), "Q7ZP2M9XK4RT6WBN")),
        ("Anthropic key", made(concat!("sk-", "ant-api03-"), 90)),
        ("OpenAI key", made(concat!("sk-", "proj-"), 80)),
        ("OpenAI key", format!("{}{}{}{}", concat!("sk", "-"), &RANDOM[..20], concat!("T3Blbk", "FJ"), &RANDOM[20..40])),
    ] {
        for text in [token.clone(), format!("KEY={token}\n"), format!("\"key\": \"{token}\",")] {
            assert_eq!(found(&text), [(kind, true)], "{kind}");
        }
        assert!(found(&format!("x{token}")).is_empty() || kind == "Slack webhook", "{kind} inside a word");
        assert!(!find(&token)[0].hint().contains(&token[token.len() - 12..]), "{kind}");
    }
    assert_eq!(found(&made(concat!("sk", "_test_"), 30)), [("Stripe test key", false)]);
    assert_eq!(found(&made(concat!("AI", "za"), 35)), [("Google API key", false)]);
    let secret = format!("aws_secret_access_key = {}", &RANDOM[..40]);
    assert_eq!(found(&secret), [("AWS secret key", true)]);
}

#[test]
fn ordinary_text_and_examples_are_left_alone() {
    for text in [
        "",
        "npm_config_registry_of_the_whole_company_that_is_long",
        "the ghp_ prefix, or github_pat_ for the newer ones",
        "ciorecordlookupserviceimplementation1",
        "risk-ant-hill-and-a-very-long-name-of-a-style-sheet-class-1234567890",
        "sk-proj-short",
        "xoxb-your-token-here-and-some-more-words-to-be-long",
        "commit 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        "sha512-Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua==",
        "if text.starts_with(\"-----BEGIN PRIVATE KEY-----\") { return Err(\"a key\") }",
        "-----BEGIN PUBLIC KEY-----\nQz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua\n-----END PUBLIC KEY-----",
    ] {
        assert_eq!(found(text), [], "{text}");
    }
    for filled in ["x", "1", "ab"] {
        assert_eq!(found(&format!("{}{}", concat!("gh", "p_"), filled.repeat(36))), []);
    }
    // The example of the documentation of AWS.
    assert_eq!(found(&format!("{}{}", concat!("AK", "IA"), "IOSFODNN7EXAMPLE")), []);
}

#[test]
fn private_keys_are_found_in_every_shape() {
    let (first, last) = (&RANDOM[..64], "Zm9vYmFy==");
    let begin = |sort: &str| format!("-----BEGIN {sort}{}-----", concat!("PRIVATE", " KEY"));
    let end = |sort: &str| format!("-----END {sort}PRIVATE KEY-----");
    for text in [
        format!("{}\n{first}\n{last}\n{}\nafter", begin(""), end("")),
        format!("{}\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,AB\n\n{first}\n{last}\n{}", begin("RSA "), end("RSA ")),
        format!("{{\"private_key\": \"{}\\n{first}\\n{last}\\n{}\\n\"}}", begin(""), end("")),
        format!("KEY=\"{}\n{first}\n{last}\n{}\"", begin("OPENSSH "), end("OPENSSH ")),
        format!("    \"{}\\n\" +\n    \"{first}\\n\" +\n    \"{last}\\n\"", begin("EC ")),
    ] {
        let found = find(&text);
        assert_eq!((found.len(), found[0].kind, found[0].hint().as_str()), (1, "private key", ""), "{text}");
        assert!(found[0].secret.starts_with(first), "{text}: {}", found[0].secret);
    }
}

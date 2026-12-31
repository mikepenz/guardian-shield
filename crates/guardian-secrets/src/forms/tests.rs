//! Every token here is made up, and built from parts so that nothing in this file looks like one.

use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};

/// Random-looking letters and digits.
const RANDOM: &str = "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua";

fn run(length: usize) -> String {
    RANDOM.chars().cycle().take(length).collect()
}

fn hex(length: usize) -> String {
    "3f9a1c7e5b2d8046".chars().cycle().take(length).collect()
}

/// Small letters and the digits 2 to 7.
fn low(length: usize) -> String {
    "qz7vk5mwp2rt4yb6nc3hd".chars().cycle().take(length).collect()
}

fn id() -> String {
    format!("{}-{}-{}-{}-{}", hex(8), hex(4), hex(4), hex(4), hex(12))
}

fn found(text: &str) -> Vec<(&'static str, bool)> {
    find(text).into_iter().map(|m| (m.kind, m.sure)).collect()
}

/// A published example with a right checksum. The token itself was never real.
fn checked() -> String {
    format!("{}{}", concat!("gh", "p_"), "zQWBuTSOoRi4A9spHcVY5ncnsDkxkJ0mLq17")
}

/// Signed data with these claims. The signature is no signature.
fn signed(claims: &str) -> String {
    let part = |json: &str| URL_SAFE_NO_PAD.encode(json);
    format!("{}.{}.{}", part(r#"{"alg":"HS256","typ":"JWT"}"#), part(claims), run(43))
}

/// A GitLab token with routing data, its checksum right.
fn routable() -> String {
    let body = format!("{}.01.{}", run(30), "0u");
    let sum = written(crc32(format!("glpat-{body}").bytes()), b"0123456789abcdefghijklmnopqrstuvwxyz", 7);
    format!("glpat-{body}{sum}")
}

/// An age key with its checksum right.
fn age_key() -> String {
    const DIGITS: &[u8; 32] = b"QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L";
    let data: String = DIGITS.iter().cycle().skip(3).step_by(7).take(52).map(|&b| b as char).collect();
    let start = "AGE-SECRET-KEY-1";
    let sum = age::sum(start, &format!("{data}QQQQQQ")) ^ 1;
    let check: String = (0..6).map(|i| DIGITS[(sum >> (5 * (5 - i)) & 31) as usize] as char).collect();
    format!("{start}{data}{check}")
}

/// A GitHub or npm token after `start`, its checksum that of another or its own.
fn with_checksum(start: &str) -> String {
    checked().replacen("ghp_", start, 1)
}

fn crates_token(right: bool) -> String {
    let body = run(31);
    let digits = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let check = usize::from(body.bytes().fold(0, |sum, b| sum ^ b)) % 62;
    format!("cio_tp_{body}{}", digits[(check + usize::from(!right)) % 62] as char)
}

fn grafana_token(right: bool) -> String {
    let secret = format!("glsa_{}", run(32));
    let sum = crc32(secret.bytes()) ^ u32::from(!right);
    format!("{secret}_{:08x}", sum.swap_bytes())
}

fn pem(sort: &str) -> String {
    let name = format!("{sort}KEY");
    format!("-----BEGIN {name}-----\n{}\n-----END {name}-----\n", run(64))
}

/// Of each form: what it is called, whether it stops a commit, one that is one and one that only nearly is.
fn cases() -> Vec<(&'static str, bool, String, String)> {
    let (github, aws, azure, google) = ("GitHub token", "AWS access key", "Azure key", "Google OAuth token");
    let putty = |lines: &str| {
        format!(
            "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\nPublic-Lines: 1\n{}\n{lines}: 1\n{}\nPrivate-MAC: ab",
            run(44),
            run(44)
        )
    };
    let account = format!("{}-{}-{}-{}-{}", run(6), run(11), run(5), run(5), run(5)).to_uppercase();
    vec![
        (github, true, checked(), format!("ghp_{}", run(30))),
        (github, true, format!("github_pat_{}", run(82)), format!("github_pat_{}", run(40))),
        (github, true, format!("ghs_{}.{}.{}", run(40), run(50), run(40)), format!("ghs_{}.{}", run(30), run(20))),
        (aws, true, format!("AKIA{}", "Q7ZP2M9XK4RT6WBN"), format!("AKIA{}", "Q7ZP2M9XK4RT6WBn")),
        ("AWS secret key", true, format!("aws_secret_access_key = {}", run(40)), format!("aws_secret_access_key = {}", run(39))),
        ("AWS Bedrock key", true, format!("ABSK{}", run(120)), format!("ABSK{}", run(50))),
        ("AWS Bedrock key", true, format!("bedrock-api-key-{}", run(120)), format!("bedrock-api-key-{}", run(50))),
        ("OpenAI key", true, format!("sk-proj-{}", run(80)), "sk-proj-short".into()),
        ("OpenAI key", true, format!("sk-{}T3BlbkFJ{}", run(20), run(20)), format!("sk-{}", run(48))),
        ("Anthropic key", true, format!("sk-ant-api03-{}", run(90)), format!("sk-ant-{}", run(20))),
        ("Google API key", false, format!("AIza{}", run(35)), format!("AIza{}", run(30))),
        ("Google auth key", true, format!("AQ.Ab8{}", run(50)), format!("AQ.Ab8{}", run(20))),
        ("Google auth key", false, format!("AQ.{}", run(50)), format!("AQ.{}", run(20))),
        ("Google OAuth client secret", true, format!("GOCSPX-{}", run(28)), format!("GOCSPX-{}", run(10))),
        (google, false, format!("1//{}", run(60)), format!("1//{}", run(10))),
        (google, false, format!("ya29.{}", run(60)), format!("ya29.{}", run(10))),
        ("Slack token", true, format!("xoxb-123456789012-123456789012-{}", run(24)), format!("xoxb-{}", run(40))),
        ("Slack token", true, format!("xoxe.xoxp-1-{}", run(70)), format!("xoxe-{}", run(20))),
        ("Slack token", true, format!("xoxd-{}%2F{}", run(40), run(30)), format!("xoxd-{}", run(20))),
        (
            "Slack webhook",
            true,
            format!("https://hooks.slack.com/services/T{}/B{}/{}", run(10), run(10), run(24)),
            "https://hooks.slack.com/services/T000/B000".into(),
        ),
        ("Stripe key", true, format!("sk_live_{}", run(40)), format!("sk_live_{}", run(10))),
        ("Stripe key", true, format!("sk_org_live_{}", run(40)), format!("sk_org_live_{}", run(10))),
        ("Stripe test key", false, format!("sk_test_{}", run(30)), format!("sk_test_{}", run(10))),
        ("Stripe webhook secret", true, format!("whsec_{}", run(32)), format!("whsec_{}", run(10))),
        ("Stripe webhook secret", false, format!("whsec_{}", run(26)), "whsec_".into()),
        ("GitLab token", true, format!("glpat-{}", run(20)), format!("glpat-{}", run(10))),
        ("GitLab token", true, routable(), format!("glpat-{}.01.{}", run(10), run(9))),
        ("GitLab token", false, format!("glffct-{}", run(20)), format!("glffct-{}", run(10))),
        ("GitLab token", true, format!("glwt-{}", run(30)), "glwt-a-long-name-of-a-style-sheet-class".into()),
        (azure, true, format!("{}+ASt{}A==", run(76), run(5)), format!("{}+ASt{}A==", run(70), run(5))),
        (azure, true, format!("{}+ASbA{}=", run(33), run(5)), format!("{}+ASbZ{}=", run(33), run(5))),
        (azure, true, format!("{}AzFu{}A==", run(44), run(5)), format!("{}AzFu{}B==", run(44), run(5))),
        (azure, true, format!("{}AzSeA{}", run(42), run(5)), format!("{}AzSeA{}", run(41), run(5))),
        (azure, true, format!("{}JQQJ9{}", run(52), run(27)), format!("{}JQQJ9{}", run(50), run(27))),
        ("Azure client secret", true, format!("{}7Q~{}", run(3), run(34)), format!("{}7Q~{}", run(3), run(20))),
        (azure, true, format!("AccountName=x;AccountKey={}==", run(86)), format!("AccountKey={}", run(40))),
        (
            azure,
            true,
            format!("Endpoint=sb://x.servicebus.windows.net/;SharedAccessKey={}=", run(43)),
            format!("SharedAccessKey={}=", run(43)),
        ),
        ("npm token", true, with_checksum("npm_"), format!("npm_{}", run(20))),
        ("PyPI token", true, format!("pypi-AgE{}", run(90)), format!("pypi-{}", run(90))),
        ("crates.io token", true, format!("cio{}", run(32)), format!("cio{}", run(31))),
        ("crates.io token", true, crates_token(true), format!("cio_tp_{}", run(31))),
        ("crates.io token", false, crates_token(false), "cio_tp_".into()),
        ("RubyGems key", true, format!("rubygems_{}", hex(48)), format!("rubygems_{}", hex(20))),
        ("NuGet key", true, format!("oy2{}", low(43)), format!("oy2{}", low(40))),
        ("Docker Hub token", true, format!("dckr_pat_{}", run(27)), format!("dckr_pat_{}", run(20))),
        ("Cloudflare token", true, format!("cfut_{}", run(48)), format!("cfut_{}", run(20))),
        ("Cloudflare token", true, format!("cfoat_{}", run(48)), format!("cfoat_{}", run(20))),
        ("Cloudflare origin key", true, format!("v1.0-{}-{}", hex(24), hex(146)), format!("v1.0-{}-{}", hex(24), hex(100))),
        ("Atlassian token", true, format!("ATCTT3xFfG{}", run(60)), format!("ATCTT3xFfG{}", run(20))),
        ("Atlassian token", true, format!("ATATT3{}=1A2B", run(150)), format!("ATATT3{}", run(50))),
        ("Atlassian token", false, format!("ATBB{}", run(32)), format!("ATBB{}", run(10))),
        ("Atlassian token", true, format!("BBDC-{}", run(40)), format!("BBDC-{}", run(10))),
        ("Buildkite token", true, format!("bkua_{}", run(40)), format!("bkua_{}", run(20))),
        ("CircleCI token", true, format!("CCIPAT_{}", run(60)), format!("CCIPAT_{}", run(30))),
        ("Sourcegraph token", true, format!("sgp_{}_{}", hex(16), hex(40)), format!("sgp_{}", hex(30))),
        ("DigitalOcean token", true, format!("dop_v1_{}", hex(64)), format!("dop_v1_{}", hex(40))),
        ("Heroku token", true, format!("HRKU-{}", run(60)), format!("HRKU-{}", run(20))),
        ("Fly.io token", true, format!("fm2_{}", run(120)), format!("fm2_{}", run(40))),
        ("Fly.io token", true, format!("fo1_{}", run(43)), format!("fo1_{}", run(20))),
        ("Vercel token", true, format!("vcp_{}", run(56)), format!("vcp_{}", run(20))),
        ("Netlify token", true, format!("nfp_{}", run(40)), format!("nfp_{}", run(20))),
        ("Supabase secret key", true, format!("sb_secret_{}", run(31)), format!("sb_secret_{}", run(10))),
        ("Supabase token", true, format!("sbp_{}", hex(40)), format!("sbp_{}", hex(30))),
        (
            "Supabase service key",
            true,
            signed(r#"{"iss":"supabase","role":"service_role"}"#),
            signed(r#"{"iss":"supabase","role":"anon"}"#),
        ),
        ("signed web token", false, signed(r#"{"sub":"7","exp":4102444800}"#), signed(r#"{"sub":"7","exp":1}"#)),
        ("PlanetScale token", true, format!("pscale_tkn_{}", run(43)), format!("pscale_tkn_{}", run(10))),
        ("Neon key", true, format!("napi_{}", run(64)), format!("napi_{}", run(30))),
        ("Databricks token", true, format!("dapi{}-2", hex(32)), format!("dapi{}", hex(31))),
        ("Pulumi token", true, format!("pul-{}", hex(40)), format!("pul-{}", hex(30))),
        ("Terraform Cloud token", true, format!("{}.atlasv1.{}", run(14), run(67)), format!("{}.atlasv1.{}", run(10), run(67))),
        ("Vault token", true, format!("hvs.{}", run(90)), format!("hvs.{}", run(10))),
        ("Vault token", false, format!("hvs.{}", run(30)), "hvs.".into()),
        ("Doppler token", true, format!("dp.st.dev.{}", run(43)), format!("dp.pt.{}", run(10))),
        ("1Password service token", true, format!("ops_eyJ{}", run(250)), format!("ops_eyJ{}", run(50))),
        ("1Password Secret Key", true, format!("A3-{account}"), format!("A3-{}", &account[..20])),
        ("Tailscale key", true, format!("tskey-auth-{}-{}", run(12), run(32)), format!("tskey-auth-{}", run(12))),
        ("OpenRouter key", true, format!("sk-or-v1-{}", hex(64)), format!("sk-or-v1-{}", hex(20))),
        ("DeepSeek key", false, format!("sk-{}", hex(32)), format!("sk-{}", hex(31))),
        ("Hugging Face token", true, format!("hf_{}", run(34)), format!("hf_{}", run(30))),
        ("Hugging Face OAuth token", false, format!("hf_oauth_{}", run(40)), format!("hf_oauth_{}", run(10))),
        ("Baseten key", false, format!("b10_{}.{}", run(8), run(32)), format!("b10_{}", run(20))),
        ("Replicate token", true, format!("r8_{}", run(37)), format!("r8_{}", run(30))),
        ("Groq key", true, format!("gsk_{}", run(52)), format!("gsk_{}", run(20))),
        ("xAI key", true, format!("xai-{}", run(80)), format!("xai-{}", run(40))),
        ("Perplexity key", true, format!("pplx-{}", run(48)), format!("pplx-{}", run(20))),
        ("LangSmith key", true, format!("lsv2_pt_{}_{}", hex(32), hex(10)), format!("lsv2_pt_{}", hex(32))),
        ("Langfuse key", true, format!("sk-lf-{}", id()), format!("pk-lf-{}", id())),
        ("ElevenLabs key", true, format!("sk_{}", hex(48)), format!("sk_{}", hex(40))),
        ("NVIDIA key", true, format!("nvapi-{}", run(64)), format!("nvapi-{}", run(30))),
        ("Cerebras key", true, format!("csk-{}", low(48)), format!("csk-{}", low(40))),
        ("Tavily key", true, format!("tvly-{}", run(32)), format!("tvly-{}", run(10))),
        ("Pinecone key", true, format!("pcsk_{}", run(70)), format!("pcsk_{}", run(20))),
        ("Weights & Biases key", true, format!("wandb_v1_{}", run(77)), format!("wandb_v1_{}", run(30))),
        ("Together AI key", true, format!("tgp_v1_{}", run(43)), format!("tgp_v1_{}", run(20))),
        ("E2B key", true, format!("e2b_{}", hex(40)), format!("e2b_{}", hex(30))),
        ("Linear key", true, format!("lin_api_{}", run(40)), format!("lin_api_{}", run(20))),
        ("Notion token", true, format!("ntn_12345678901{}", run(35)), format!("ntn_{}", run(46))),
        ("Figma token", true, format!("figd_{}", run(40)), format!("figd_{}", run(20))),
        ("Postman key", true, format!("PMAK-{}-{}", hex(24), hex(34)), format!("PMAK-{}", hex(24))),
        ("Sentry token", true, format!("sntryu_{}", hex(64)), format!("sntryu_{}", hex(40))),
        ("Sentry token", true, format!("sntrys_{}_{}", run(40), run(43)), format!("sntrys_{}", run(80))),
        ("Sentry token", true, format!("sntryh_{}", hex(64)), format!("sntryh_{}", hex(30))),
        ("Datadog token", true, format!("ddpat_{}", run(40)), format!("ddpat_{}", run(10))),
        ("New Relic key", true, format!("NRAK-{}", run(27)), format!("NRAK-{}", run(20))),
        ("New Relic key", true, format!("NRII-{}", run(32)), format!("NRII-{}", run(10))),
        ("Grafana token", true, grafana_token(true), format!("glsa_{}", run(32))),
        ("Grafana token", false, grafana_token(false), "glsa_".into()),
        ("Grafana token", true, format!("glc_eyJ{}", run(60)), format!("glc_eyJ{}", run(20))),
        ("PostHog key", true, format!("phx_{}", run(43)), format!("phc_{}", run(43))),
        ("SendGrid key", true, format!("SG.{}.{}", run(22), run(43)), format!("SG.{}", run(22))),
        ("Resend key", true, format!("re_{}_{}", run(8), run(24)), format!("re_{}", run(8))),
        ("Shopify token", true, format!("shpat_{}", hex(32)), format!("shpat_{}", hex(20))),
        ("Square token", true, format!("sq0atp-{}", run(22)), format!("sq0atp-{}", run(10))),
        ("Plaid token", true, format!("access-production-{}", id()), "access-production-eu".into()),
        ("Plaid test token", false, format!("access-sandbox-{}", id()), "access-sandbox-test".into()),
        (
            "Discord webhook",
            true,
            format!("https://discord.com/api/webhooks/123456789012345678/{}", run(68)),
            format!("https://discord.com/api/webhooks/123/{}", run(68)),
        ),
        ("Contentful token", true, format!("CFPAT-{}", run(43)), format!("CFPAT-{}", run(10))),
        ("Mapbox secret token", true, format!("sk.eyJ1{}.{}", run(40), run(22)), format!("pk.eyJ1{}.{}", run(40), run(22))),
        ("Mapbox temporary token", false, format!("tk.eyJ1{}.{}", run(40), run(22)), format!("tk.eyJ1{}", run(40))),
        ("Telegram bot token", false, format!("123456789:AA{}", run(33)), format!("1234567:AA{}", run(33))),
        ("Twilio secret", false, format!("TWILIO_AUTH_TOKEN=\"{}\"", run(32)), "TWILIO_AUTH_TOKEN=\"${TWILIO_AUTH_TOKEN}\"".into()),
        ("Mailgun key", false, format!("MAILGUN_API_KEY=key-{}", hex(32)), format!("SORT_key-{}", hex(32))),
        ("Mailchimp key", false, format!("{}-us14", hex(32)), format!("{}-us14", hex(31))),
        ("JetBrains token", false, format!("perm:{}.{}.{}", run(12), run(12), run(30)), format!("perm:{}", run(50))),
        ("Render key", false, format!("rnd_{}", run(28)), format!("rnd_{}", run(20))),
        ("Firecrawl key", false, format!("fc-{}", hex(32)), format!("fc-{}", hex(31))),
        ("Storyblok token", false, format!("{}tt-123456-{}", run(22), run(20)), format!("{}tt-{}", run(22), run(20))),
        (
            "Storyblok token",
            true,
            format!("{}{}_{}", concat!("sb_", "pat_"), run(23), run(19)),
            format!("{}{}", concat!("sb_", "pat_"), run(20)),
        ),
        ("private key", true, pem("PRIVATE "), pem("PUBLIC ")),
        ("private key", true, STANDARD.encode(pem("PRIVATE ")), STANDARD.encode(pem("PUBLIC "))),
        ("private key", true, putty("Private-Lines"), putty("More-Lines")),
        ("age secret key", true, age_key(), format!("AGE-SECRET-KEY-1{}", &age_key()[16..60])),
        (
            "password in an address",
            false,
            format!("postgres://app:{}@db.prod.internal:5432/main", run(12)),
            format!("postgres://app:{}@localhost:5432/main", run(12)),
        ),
        (
            "password in an address",
            false,
            format!("https://ci:{}@git.acme.io/repo.git", run(12)),
            "https://ci:${CI_PASSWORD}@git.acme.io/repo.git".into(),
        ),
    ]
}

#[test]
fn each_form_is_told_and_what_only_nearly_is_one_is_not() {
    for (kind, sure, token, near) in cases() {
        for text in [token.clone(), format!("KEY={token}\n"), format!("\"key\": \"{token}\",")] {
            // Some are told by the name before them, which stands at the start of the token here.
            assert_eq!(found(&text), [(kind, sure)], "{kind}: {text}");
        }
        assert_eq!(found(&near), [], "{kind}: {near}");
        let hint = find(&token)[0].hint();
        assert!(!hint.contains(&token[token.len() - 12..]), "{kind}: {hint}");
    }
}

#[test]
fn every_form_has_a_case() {
    let told: Vec<_> = cases().into_iter().map(|c| c.0).collect();
    for form in ALL.iter().flat_map(|issuer| issuer.forms) {
        assert!(told.contains(&form.kind), "{}", form.kind);
    }
    assert!(services().any(|s| s == ("GitHub", true)) && services().any(|s| s == ("Telegram", false)));
    assert!(services().all(|(name, _)| !name.is_empty()));
}

#[test]
fn the_checksum_tells_a_token_from_text_that_looks_alike() {
    let mut wrong = checked();
    wrong.replace_range(10..11, "a");
    assert_eq!(found(&wrong), [("GitHub token", false)], "only worth a warning");
    assert_eq!(found(&with_checksum("npm_").replace("Lq17", "Lq18")), [("npm token", false)]);
    let mut changed = routable();
    changed.replace_range(8..9, "a");
    assert_eq!(found(&changed), [("GitLab token", false)]);
    assert_eq!(found(&age_key().replacen("KEY-1", "KEY-1Q", 1)[..74]), [("age secret key", false)]);
    assert_eq!(find(&checked())[0].hint(), format!("{}…Lq17", concat!("gh", "p_")));
    // Published examples of the checksum that age uses.
    assert_eq!(age::sum("A1", "2UEL5L"), 1);
    assert_eq!(age::sum("ABCDEF1", "QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7LMQQQXW"), 1);
}

#[test]
fn a_token_is_found_after_a_written_out_character_but_not_inside_a_word() {
    let token = format!("sk-ant-{}", run(60));
    for before in ["\\n", "\\t", "\\r", "token%3D", "a%3a", "\\u003d", "_", "é"] {
        assert_eq!(found(&format!("{before}{token}")), [("Anthropic key", true)], "{before}");
    }
    for before in ["x", "7", "sn", "%3"] {
        assert_eq!(found(&format!("{before}{token}")), [], "{before}");
    }
}

#[test]
fn ordinary_text_and_examples_are_left_alone() {
    for text in [
        "",
        "npm_config_registry_of_the_whole_company_that_is_long",
        "the ghp_ prefix, or github_pat_ for the newer ones",
        "ciorecordlookupserviceimplementation1",
        "risk-ant-hill-and-a-very-long-name-of-a-style-sheet-class-1234567890",
        "xoxb-your-token-here-and-some-more-words-to-be-long",
        "commit 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        "sha512-Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZq1Mx6Bd9Ty2Rh7Fj4Gs0Lc5Ua==",
        "if text.starts_with(\"-----BEGIN PRIVATE KEY-----\") { return Err(\"a key\") }",
        "postgres://user:password@db.acme.io/x and redis://:changeme@cache.acme.io",
        "mysql://root:secret@127.0.0.1:3306 https://user@host.io/a:b@c http://a:b@example.com",
        "rnd_generator_of_the_default_sort re_export_of_everything_we_have dapi_version",
        "BEGIN:AAAA 12:AAAA sk_SK_locale pul-down-menu fc-item--active hf_hub_download_and_cache",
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
    let (first, last) = (&run(64), "Zm9vYmFy==");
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

#[test]
fn encoded_data_holds_no_token() {
    let token = format!("{}{}", concat!("1", "//"), "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0TeVw3nP8kZ");
    let data = "aB3+dE/f".repeat(20);
    assert!(find(&format!("{data}/{token}")).is_empty());
    assert!(find(&format!("{data}+{token}")).is_empty());
    // After a path or on its own it still is one.
    assert_eq!(find(&format!("https://a.example.org/b/{token}")).len(), 1);
    assert_eq!(find(&format!("{data} {token}")).len(), 1);
}

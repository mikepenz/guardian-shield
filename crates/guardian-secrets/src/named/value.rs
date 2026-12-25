//! Whether a value looks like a secret, and not like a word, a name in code, a path, an address or a sentence.

use crate::values::{is_real, words};

/// Fewer characters than this are hardly a password, and tokens and keys are longer still.
const PASSWORD: usize = 8;
const TOKEN: usize = 12;
/// Words that are put where a secret goes, also with digits and signs around them.
const STAND_INS: &[&str] = &[
    "password",
    "passw",
    "pass",
    "psswrd",
    "pwd",
    "secret",
    "token",
    "key",
    "apikey",
    "test",
    "admin",
    "changeme",
    "mypassword",
    "mysecret",
    "testpassword",
    "testtoken",
    "testsecret",
];

pub fn is_secret(value: &str, password: bool) -> bool {
    let least = if password { PASSWORD } else { TOKEN };
    if !(least..=200).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_graphic()) || !is_real(value) {
        return false;
    }
    !is_elsewhere(value) && !is_made_up(value) && has_the_makeup(value, password)
}

/// A path, an address, a reference or a piece of code, rather than the secret itself.
fn is_elsewhere(value: &str) -> bool {
    let starts = [
        "/", "./", "../", "~/", ".", "#", "[", "{", "@", "$", "<", "^", "arn:", "vault:", "env:", "file:", "ssm:", "enc:", "ENC[", "sha1-",
        "sha256-", "sha512-", "sha256:",
    ];
    let holds = ["://", "${", "{{", "#{", "%s", "%d", "%(", "\\"];
    let both = |a: char, b: char| value.contains(a) && value.contains(b);
    let email = value.split_once('@').is_some_and(|(_, host)| host.contains('.'));
    starts.iter().any(|s| value.starts_with(s))
        || holds.iter().any(|h| value.contains(h))
        || both('{', '}')
        || both('<', '>')
        || both('(', ')')
        || both('[', ']')
        || email
}

/// Put there to be replaced.
fn is_made_up(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let marks =
        ["example", "dummy", "changeme", "change-me", "change_me", "placeholder", "redacted", "xxx", "***", "...", "insert", "replace"];
    let letters: String = value.chars().filter(char::is_ascii_alphabetic).collect();
    value.starts_with("your") || marks.iter().any(|m| value.contains(m)) || STAND_INS.contains(&letters.as_str())
}

/// A word with a few digits at its end, as `oauth2`.
fn is_wordish(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Letters, and for a password a digit or a sign, for a token or key a digit. Names made of words do not count.
fn has_the_makeup(value: &str, password: bool) -> bool {
    // What ends a label does not make it a secret.
    let core = value.trim_end_matches(['!', '?', '*', ':', '.', ',', ';']);
    let digit = core.bytes().any(|b| b.is_ascii_digit());
    let sign = core.bytes().any(|b| b.is_ascii_punctuation() && !b"_-.:/".contains(&b));
    if !value.bytes().any(|b| b.is_ascii_alphabetic()) || !(digit || (password && sign)) {
        return false;
    }
    let plain = value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b));
    let parts: Vec<&str> = value.split(['_', '-', '.', ':', '/']).filter(|p| !p.is_empty()).collect();
    // `my-secret-2`, though `Summer_2024` may well be a password. For tokens and keys also `accessToken2`.
    let joined = parts.len() > 1 && parts.iter().all(|p| is_wordish(p)) && !(password && value.bytes().any(|b| b.is_ascii_uppercase()));
    let name = plain && (joined || (!password && words(value).iter().all(|w| is_wordish(w))));
    !name
}

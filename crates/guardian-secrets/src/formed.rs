//! What the forms of tokens and keys tell in any file, on top of what its source reads there. So a token is also found
//! in an alias, a command, a header or a comment.

use crate::{
    Finding, Kind, forms, keys,
    plan::{Step, Vault},
    sources::Hit,
};
use std::collections::HashSet;

fn kind(form: &str) -> Kind {
    match form {
        "private key" | "age secret key" => Kind::PrivateKey,
        "password in an address" => Kind::Password,
        "signed web token" => Kind::SessionToken,
        form if form.ends_with("access key") => Kind::AccessKey,
        _ => Kind::Token,
    }
}

/// Those on lines that `told` does not cover. A secret that stands in the file twice is told once.
pub fn hits(text: &str, told: &[Hit]) -> Vec<Hit> {
    let covered: HashSet<usize> = told.iter().flat_map(|h| h.line..=h.line + h.more_lines).collect();
    let mut matches = Vec::new();
    let (mut line, mut at) = (1, 0);
    for m in forms::find(text) {
        line += text.get(at..m.at).map_or(0, |t| t.bytes().filter(|&b| b == b'\n').count());
        at = m.at;
        if m.kind == "private key" && !text.get(m.at..).is_some_and(keys::is_open_in) {
            continue;
        }
        matches.push((line, m));
    }
    // What the source told, also where it stands a second time.
    let mut seen: HashSet<&str> = matches.iter().filter(|(line, _)| covered.contains(line)).map(|(_, m)| m.secret.as_str()).collect();
    let mut hits = Vec::new();
    for (line, m) in &matches {
        if !covered.contains(line) && seen.insert(&m.secret) {
            hits.push(Hit::formed(*line, m.kind, kind(m.kind), m.prefix));
        }
    }
    hits
}

/// How to keep a secret that no setting is named after.
pub fn steps(finding: &Finding, vault: Vault) -> [Step; 2] {
    let file = finding.file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let item = vault.item(&[file, &finding.key, &finding.line.to_string()]);
    [
        vault.store(&item, &format!("the secret on line {} of the file", finding.line)),
        Step::copy(
            "Where a command or a setting needs it, use this reference and start the command through the password manager.",
            vault.reference(&item),
        ),
    ]
}

pub fn rotate() -> Step {
    Step::say("Where it was issued, make a new one, put it into the item and revoke the old one.")
}

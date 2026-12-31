//! What the forms of tokens and keys tell in any file, on top of what its source reads there. So a token is also found
//! in an alias, a command, a header or a comment.

use crate::{
    Finding,
    engine::{self, Forms, Rules},
    plan::{Step, Vault},
    sources::Hit,
};
use std::collections::HashSet;

/// Those on lines that `told` does not cover. A secret that stands in the file twice is told once.
pub fn hits(text: &str, told: &[Hit]) -> Vec<Hit> {
    let covered: HashSet<usize> = told.iter().flat_map(|h| h.line..=h.line + h.more_lines).collect();
    let mut matches = Vec::new();
    let (mut line, mut at) = (1, 0);
    for found in engine::detect(text, &[&Forms { locked_keys: false }, &Rules]) {
        line += text.get(at..found.at).map_or(0, |t| t.bytes().filter(|&b| b == b'\n').count());
        at = found.at;
        matches.push((line, found));
    }
    // What the source told, also where it stands a second time.
    let mut seen: HashSet<&str> = matches.iter().filter(|(line, _)| covered.contains(line)).map(|(_, d)| d.secret.as_str()).collect();
    let mut hits = Vec::new();
    for (line, found) in &matches {
        if !covered.contains(line) && seen.insert(&found.secret) {
            // Only the public start of the token: these lie in files, where the line says which one it is.
            let prefix = found.hint.split('…').next().unwrap_or_default();
            hits.push(Hit { secret: Some(found.secret.clone()), ..Hit::formed(*line, found.label, found.kind, prefix) });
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

//! Whether a secret is already in a commit that exists. Then a new commit does not add it: it comes from a rebase, a
//! merge or a cherry-pick, and stopping that would help nobody.

use crate::{Finding, git::Git};
use std::{collections::HashSet, io};

/// How far back it looks, and how many versions of files it reads.
const COMMITS: &str = "--max-count=300";
const VERSIONS: usize = 100;

/// For each finding, whether its file holds it in one of the commits `from` or before. Names that do not exist are
/// passed over.
pub fn holds(git: &Git, from: &[&str], findings: &[Finding]) -> io::Result<Vec<bool>> {
    let mut args = vec!["rev-list", "--ignore-missing", COMMITS];
    args.extend(from);
    // There may be nothing to start from, which is no error here.
    let commits = git.text(&args).unwrap_or_default();
    let mut known = vec![false; findings.len()];
    for (finding, known) in findings.iter().zip(&mut known) {
        if finding.secret.is_empty() || finding.file.contains('\n') || commits.is_empty() {
            continue;
        }
        let ask: String = commits.lines().map(|c| format!("{c}:{}\n", finding.file)).collect();
        let (answers, _) = git.read(&["cat-file", "--batch-check"], ask.into_bytes(), 1 << 20)?;
        // Most commits have the same version of the file.
        let mut versions = HashSet::new();
        for line in String::from_utf8_lossy(&answers).lines() {
            let mut parts = line.split(' ');
            let (Some(id), Some("blob"), Some(size)) = (parts.next(), parts.next(), parts.next().and_then(|s| s.parse::<u64>().ok()))
            else {
                continue;
            };
            if size <= 2 << 20 && versions.len() < VERSIONS && versions.insert(id.to_owned()) {
                let (content, _) = git.read(&["cat-file", "blob", id], Vec::new(), 2 << 20)?;
                if contains(&String::from_utf8_lossy(&content), &finding.secret) {
                    *known = true;
                    break;
                }
            }
        }
    }
    Ok(known)
}

fn contains(content: &str, secret: &str) -> bool {
    // A private key is kept as one run of characters, but stands on several lines.
    content.contains(secret) || (secret.len() >= 48 && content.replace("\\n", "").split_whitespace().collect::<String>().contains(secret))
}

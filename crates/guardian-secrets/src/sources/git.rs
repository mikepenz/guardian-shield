//! Logins that Git has in files: saved credentials, and addresses with a password in its settings and in the remotes
//! of repositories.

use super::{Hit, Place, tool::Tool};
use crate::reach::Rank;
use crate::{Kind, values};

/// The password of each address on a line, under the name of its server.
fn addresses(line: &str) -> impl Iterator<Item = (&str, &str)> {
    line.match_indices("://").filter_map(|(at, _)| {
        let before = line[..at].chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '+').count();
        let scheme = at - before;
        let end = line[at..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ']')).map_or(line.len(), |i| at + i);
        let address = &line[scheme..end];
        let (_, password) = values::judge("url", address)?;
        let host = address.rsplit_once('@')?.1.split(['/', '?', '#']).next()?;
        Some((host, password))
    })
}

fn read(text: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with(['#', ';']) {
            continue;
        }
        for (host, password) in addresses(line) {
            let kind = if values::prefix(password).is_some() { Kind::Token } else { Kind::Password };
            hits.push(Hit::new(n + 1, format!("{host}.password"), kind, password));
        }
        // `extraheader = AUTHORIZATION: basic …`
        let header = line.split_once('=').filter(|(name, _)| name.trim().eq_ignore_ascii_case("extraheader"));
        if let Some((name, value)) = header.and_then(|(_, h)| h.trim().trim_matches('"').split_once(':'))
            && let Some((kind, secret)) = values::judge(name.trim(), value.trim())
        {
            hits.push(Hit::new(n + 1, "http.extraheader", kind, secret));
        }
    }
    hits
}

pub const GIT: Tool = Tool::new(
    "git",
    "Git",
    &[
        Place::File(".git-credentials"),
        Place::File(".config/git/credentials"),
        Place::File(".gitconfig"),
        Place::File(".config/git/config"),
        Place::InRepositories(".git/config"),
    ],
    read,
    &[
        ("Let Git keep logins in the keychain of macOS.", Some("git config --global credential.helper osxkeychain")),
        (
            "For a remote of a repository, set an address without the login. Put your own server and repository in.",
            Some("git remote set-url origin https://HOST/OWNER/REPOSITORY.git"),
        ),
    ],
    "On the server, revoke the token or change the password, and put the new one into the item.",
)
.ranked(Rank::Code);

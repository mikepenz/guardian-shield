//! Who is known to read what. Each line stands on its own: the places of one kind, and the programs that use them.
//! It only keeps the list quiet. A program that names itself like one of these from an installed folder passes, so this
//! is not what would protect a secret.

use super::{Folder, Opening};

/// The ids of the secret scan (`guardian-secrets`), and the file names of programs.
const READERS: &[(&[&str], &[&str])] = &[
    (&["ssh"], &["ssh", "ssh-add", "ssh-agent", "ssh-keygen", "scp", "sftp", "sshd", "sshd-session"]),
    (&["shell"], &["zsh", "bash", "sh", "fish", "direnv"]),
    (&["history"], &["zsh", "bash", "fish", "psql", "mysql", "redis-cli"]),
    (&["npm", "yarn", "bun"], &["node", "npm", "pnpm", "yarn", "bun"]),
    (&["pypi", "pip", "uv"], &["uv", "uvx", "pip", "pip3", "twine", "poetry"]),
    (&["cargo"], &["cargo"]),
    (&["gradle", "gradle-init", "maven"], &["java", "gradle", "mvn", "studio"]),
    (&["git"], &["git", "git-remote-http", "git-remote-https", "git-credential-osxkeychain", "git-credential-store"]),
    (&["netrc"], &["git-remote-https", "ftp"]),
    (&["composer"], &["php", "composer"]),
    (&["aws"], &["aws"]),
    (&["kubernetes"], &["kubectl", "helm", "k9s"]),
    (&["azure"], &["az"]),
    (&["terraform"], &["terraform", "tofu"]),
    (&["docker"], &["docker", "docker-compose", "com.docker.backend"]),
    (&["github-cli"], &["gh"]),
    (&["postgres"], &["psql", "pg_dump", "pg_restore"]),
    (&["mysql"], &["mysql", "mysqldump"]),
    (&["ai-tools"], &["claude", "Claude", "codex", "cursor", "Cursor", "gemini", "copilot", "Code Helper (Plugin)"]),
];

/// Developer, identifier and a folder that is that program's own. Only for a program that is proven to be it.
const OWN: &[(&str, &str, &str)] = &[("2BUA8C4S2C", "com.1password.1password", "~/.ssh/1Password")];

pub fn is_its_own(o: &Opening) -> bool {
    let inside = |folder: &str| o.file.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    o.sealed && OWN.iter().any(|(team, signing, folder)| o.team == *team && o.signing == *signing && inside(folder))
}

/// Files whose content opens nothing.
pub fn is_no_secret(file: &str) -> bool {
    file.starts_with("~/.ssh/") && (file.ends_with(".pub") || file.ends_with("/known_hosts") || file.ends_with("/known_hosts.old"))
}

/// Settings that are not secrets by themselves are worth listing, but not worth an alarm on their own.
pub fn is_secret(source: &str) -> bool {
    !matches!(source, "shell" | "history" | "ai-tools" | "gradle-init")
}

pub fn is_ours(o: &Opening) -> bool {
    o.signed && o.team == "6H5PB3KS9X" && o.signing.starts_with("com.mikepenz.guardianshield")
}

/// Indexing and backups, which open every file.
pub fn is_housekeeping(o: &Opening) -> bool {
    let name = name(&o.program);
    o.apple && ["mds", "mds_stores", "mdworker", "mdworker_shared", "mdsync", "backupd"].contains(&name)
}

pub fn reads_its_own(o: &Opening, source: &str) -> bool {
    let program = name(&o.program);
    // The installer of Claude Code names each program after its version.
    let versioned = source == "ai-tools" && o.program.contains("/claude/versions/") && o.signed;
    // In the home folder, anyone can put a program with any name. A signature of a developer says at least who made it.
    let placed = !matches!(Folder::of(&o.program), Folder::Home | Folder::Other) || o.signed || o.apple;
    versioned || placed && READERS.iter().any(|(sources, programs)| sources.contains(&source) && programs.contains(&program))
}

pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_named_here_exists() {
        let known: Vec<&str> = guardian_secrets::places().iter().map(|w| w.source).collect();
        for source in READERS.iter().flat_map(|(sources, _)| *sources).chain(&["shell", "history", "ai-tools", "gradle-init"]) {
            assert!(known.contains(source), "{source}");
        }
    }
}

//! Sign-ins to where code is hosted.

use super::{Entry, Rank};

pub const ALL: &[Entry] = &[
    Entry::new(
        "github",
        Rank::Code,
        "GitHub",
        "In your settings on GitHub: revoke applications and personal access tokens, and remove SSH and signing keys that you don’t need or know. The token of `gh` is usually in the keychain, not in its file.",
        "New repositories, workflows, self-hosted runners, deploy keys, releases and the security log of your account and organisations.",
    )
    .at(&[".config/gh/hosts.yml", ".config/github-copilot", ".git-credentials"]),
    Entry::new(
        "gitlab",
        Rank::Code,
        "GitLab",
        "In your settings on GitLab, revoke access tokens and remove keys that you don’t need or know.",
        "New projects, pipelines, runners and the audit events.",
    )
    .at(&[".config/glab-cli/config.yml", "Library/Application Support/glab-cli/config.yml"]),
];

//! Sign-ins to clouds and clusters.

use super::{Entry, Rank};

const MISUSE: &str = "The audit log of the account, new users, keys and roles, machines that you did not start, and the bill.";

pub const ALL: &[Entry] = &[
    Entry::new(
        "aws",
        Rank::Cloud,
        "AWS",
        "Make access keys inactive and make new ones, and end the sessions of roles and single sign-on.",
        MISUSE,
    )
    .at(&[".aws/credentials", ".aws/config", ".aws/sso/cache"]),
    Entry::new("gcloud", Rank::Cloud, "Google Cloud", "Revoke the sign-ins of `gcloud` and delete keys of service accounts.", MISUSE)
        .at(&[".config/gcloud"]),
    Entry::new("azure", Rank::Cloud, "Azure", "Sign out everywhere and make new secrets for service principals.", MISUSE).at(&[".azure"]),
    Entry::new("kubernetes", Rank::Cloud, "Kubernetes clusters", "Issue new tokens or certificates and revoke the old ones.", MISUSE)
        .at(&[".kube/config"]),
    Entry::new("terraform", Rank::Cloud, "Terraform", "Delete the API token and make a new one.", MISUSE)
        .at(&[".terraform.d/credentials.tfrc.json"]),
];

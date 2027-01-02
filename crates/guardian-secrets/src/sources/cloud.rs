//! Sign-ins of command line tools of clouds and clusters.

use super::{
    Hit, Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;

pub const KUBERNETES: Tool = Tool::new(
    "kubernetes",
    "Kubernetes",
    &[Place::File(".kube/config")],
    settings,
    &[(
        "A kubeconfig can ask a program for a sign-in that runs out by itself, with an `exec` entry. Set up the one your cluster offers, so that the file holds no token or key.",
        None,
    )],
    "Issue a new token or certificate for the cluster and revoke the old one, or remove what it gave access to.",
).ranked(Rank::Cloud);

/// The secret of gcloud's own sign-in is the same for everyone who uses gcloud.
fn without_the_public_secret(text: &str) -> Vec<Hit> {
    settings(text).into_iter().filter(|h| h.key != "client_secret").collect()
}

pub const GCLOUD: Tool = Tool::new(
    "gcloud",
    "Google Cloud",
    &[Place::File(".config/gcloud/application_default_credentials.json")],
    without_the_public_secret,
    &[(
        "gcloud keeps this file itself. Revoke it while nothing needs it; signing in again writes it anew.",
        Some("gcloud auth application-default revoke"),
    )],
    "Revoke the sign-in. A key of a service account is deleted in the console, under the account's keys.",
)
.ranked(Rank::Cloud);

pub const AZURE: Tool = Tool::new(
    "azure",
    "Azure",
    &[Place::File(".azure/msal_token_cache.json"), Place::File(".azure/service_principal_entries.json")],
    settings,
    &[("The Azure command line tool keeps these itself. Sign out while nothing needs it.", Some("az logout"))],
    "Sign out everywhere. For a service principal, make a new client secret and delete the old one.",
)
.ranked(Rank::Cloud);

/// Variables of a run and the state that it leaves, which holds what was made in the clear.
fn is_terraform(name: &str) -> bool {
    name.ends_with(".tfvars") || name.ends_with(".tfvars.json") || name.ends_with(".tfstate") || name.ends_with(".tfstate.backup")
}

pub const TERRAFORM: Tool = Tool::new(
    "terraform",
    "Terraform",
    &[Place::File(".terraformrc"), Place::File(".terraform.d/credentials.tfrc.json"), Place::InProjects(is_terraform)],
    settings,
    &[(
        "Give variables as `TF_VAR_name` and tokens as `TF_TOKEN_host` from the password manager. State belongs in a backend that encrypts it, not in the folder.",
        None,
    )],
    "Where the secret was issued, make a new one and revoke the old one. Old states and their backups still hold it.",
).ranked(Rank::Cloud)
.large();

use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind, parse,
    plan::{Step, Vault},
    values,
};

pub struct Aws;

impl Source for Aws {
    fn id(&self) -> &'static str {
        "aws"
    }
    fn title(&self) -> &'static str {
        "AWS"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".aws/credentials"), Place::File(".aws/config")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut hits = Vec::new();
        for entry in parse::ini(text) {
            let name = entry.key.to_ascii_lowercase();
            let kind = match name.as_str() {
                "aws_secret_access_key" => Kind::AccessKey,
                "aws_session_token" | "aws_security_token" => Kind::SessionToken,
                _ => continue,
            };
            if values::is_real(entry.value) {
                hits.push(Hit::new(entry.line, format!("{}.{name}", entry.section), kind, entry.value));
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let profile = finding.key.rsplit_once('.').map_or("default", |(p, _)| p);
        // The settings file writes `[profile name]`.
        let profile = profile.strip_prefix("profile ").unwrap_or(profile);
        let file = format!("~/.aws/{}", finding.file.file_name().and_then(|n| n.to_str()).unwrap_or("credentials"));
        if finding.kind == Kind::SessionToken {
            return vec![
                Step::say(format!(
                    "These are temporary credentials, so there is nothing to keep. Delete the lines of the profile {profile} from {file}."
                )),
                Step::say("Sign in again whenever you need new ones, with the sign-in your organization uses."),
            ];
        }
        let item = vault.item(&["aws", profile]);
        let id = vault.item(&["aws", profile, "key-id"]);
        let lines = format!("AWS_ACCESS_KEY_ID={}\nAWS_SECRET_ACCESS_KEY={}", vault.reference(&id), vault.reference(&item));
        let mut steps =
            vec![vault.store(&item, "the value of `aws_secret_access_key`"), vault.store(&id, "the value of `aws_access_key_id`")];
        steps.extend(vault.env_file(&item, &lines, "aws sts get-caller-identity"));
        steps.push(Step::say(format!("Delete the two key lines of the profile {profile} from {file}.")));
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Cloud
    }
    fn rotate(&self, finding: &Finding) -> Step {
        Step::say(if finding.kind == Kind::SessionToken {
            "Temporary credentials end by themselves. If they may have been seen, revoke the active sessions of the role in the IAM console, and replace any long-lived access key that made them."
        } else {
            "In the IAM console, create a second access key, put it into the two items and check that your tools work. Then deactivate the old key, and delete it later."
        })
    }
}

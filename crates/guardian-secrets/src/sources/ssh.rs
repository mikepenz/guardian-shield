use super::{Hit, Place, Source};
use crate::{
    Finding, Kind,
    plan::{Step, Vault, quote},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};

pub struct Ssh;

/// The OpenSSH format starts with a name, then the length and name of the cipher. `none` means no passphrase.
/// Only that start is decoded, never the key.
fn has_no_cipher<'a>(body: impl Iterator<Item = &'a str>) -> bool {
    let start: String = body.flat_map(|l| l.trim().chars()).take(48).collect();
    let bytes = BASE64_STANDARD.decode(start).unwrap_or_default();
    bytes.strip_prefix(b"openssh-key-v1\0").is_some_and(|rest| rest.starts_with(b"\0\0\0\x04none"))
}

impl Source for Ssh {
    fn id(&self) -> &'static str {
        "ssh"
    }
    fn title(&self) -> &'static str {
        "SSH"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::FilesIn(".ssh")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let mut lines = text.lines().enumerate();
        let Some((n, begin)) = lines.find(|(_, l)| l.starts_with("-----BEGIN ") && l.trim_end().ends_with("PRIVATE KEY-----")) else {
            return Ok(Vec::new());
        };
        let mut body = lines.map(|(_, l)| l).take_while(|l| !l.starts_with("-----END"));
        let open = match begin.trim_end() {
            "-----BEGIN OPENSSH PRIVATE KEY-----" => has_no_cipher(body),
            // The older formats say in a header line that they are encrypted.
            "-----BEGIN RSA PRIVATE KEY-----" | "-----BEGIN DSA PRIVATE KEY-----" | "-----BEGIN EC PRIVATE KEY-----" => {
                !body.any(|l| l.contains("ENCRYPTED"))
            }
            "-----BEGIN PRIVATE KEY-----" => true,
            _ => false,
        };
        Ok(open.then(|| Hit::new(n + 1, "private key", Kind::PrivateKey, "")).into_iter().collect())
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let path = quote(&finding.file);
        let item = vault.item(&["ssh", finding.file.file_name().and_then(|n| n.to_str()).unwrap_or_default()]);
        let mut steps = match vault {
            Vault::OnePassword => vec![
                Step::say(format!(
                    "In the 1Password app, open your Private (or Personal or Employee) vault and choose New Item, SSH Key, Add Private Key, Import a Key File. Pick {}. 1Password takes Ed25519 and RSA keys.",
                    finding.file.display()
                )),
                Step::say("In 1Password, open Settings, Developer, and turn on Use the SSH Agent."),
                Step::copy(
                    "Add this to ~/.ssh/config, so SSH asks 1Password for keys.",
                    "Host *\n  IdentityAgent \"~/Library/Group Containers/2BUA8C4S2C.com.1password/t/agent.sock\"",
                ),
            ],
            Vault::ProtonPass => vec![
                Step::copy(
                    "Import the key into Proton Pass.",
                    format!("pass-cli item create ssh-key import --from-private-key {path} --title {item} --vault-name Personal"),
                ),
                Step::copy("Start the SSH agent of Proton Pass, and leave it running.", "pass-cli ssh-agent start"),
                Step::copy(
                    "Add this to your shell profile, so SSH asks that agent for keys.",
                    "export SSH_AUTH_SOCK=\"$HOME/.ssh/proton-pass-agent.sock\"",
                ),
            ],
        };
        steps.push(Step::copy(
            "Move the private key file out of the way, and connect to a server you use to check that the vault's key works.",
            format!("mv {path} {path}.old"),
        ));
        steps.push(Step::copy("Then delete the file. The public key (.pub) can stay.", format!("rm {path}.old")));
        steps
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "Make a new key in the password manager, add its public key to every server and service that knows the old one, check that you get in, and remove the old public key there.",
        )
    }
}

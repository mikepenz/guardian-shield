//! Which program is on the other end. Only our own app may change what is allowed.

use core_foundation::{base::TCFType, data::CFData};
use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement};
use std::{os::fd::AsRawFd, sync::OnceLock};

/// Our app, signed by us. A build that a debugger may enter could be steered by any program.
const APP: &str = "anchor apple generic and identifier \"com.mikepenz.guardianshield\" and certificate leaf[subject.OU] = \"6H5PB3KS9X\" \
                   and !(entitlement[\"com.apple.security.get-task-allow\"] exists)";

/// The Android emulator, signed by Google for use outside the App Store.
const EMULATOR: &str = "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[subject.OU] = \"EQHXZ8M8AV\" \
                        and (identifier \"qemu-system-aarch64\" or identifier \"qemu-system-aarch64-headless\" or identifier \"qemu-system-armel\" \
                        or identifier \"qemu-system-armel-headless\" or identifier \"qemu-system-x86_64\" or identifier \"qemu-system-x86_64-headless\")";
/// Android itself downloads from here and accepts no certificate but Google's. Only this host is left alone, and only for the emulator.
pub const EMULATOR_HOST: &str = "dl.google.com";

pub fn is_emulator(pid: i32) -> bool {
    // The name is quick to look up, and rules out nearly everything. The signature decides.
    if !crate::process::path(pid).is_some_and(|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("qemu-system-"))) {
        return false;
    }
    let mut who = GuestAttributes::new();
    who.set_pid(pid);
    EMULATOR.parse().is_ok_and(|rule| runs_as(&who, &rule))
}

fn runs_as(who: &GuestAttributes, rule: &SecRequirement) -> bool {
    SecCode::copy_guest_with_attribues(None, who, Flags::NONE).is_ok_and(|code| code.check_validity(Flags::NONE, rule).is_ok())
}

pub fn is_app(stream: &tokio::net::UnixStream) -> bool {
    static RULE: OnceLock<Option<SecRequirementBox>> = OnceLock::new();
    let rule = RULE.get_or_init(|| APP.parse().ok().map(SecRequirementBox));
    rule.as_ref().is_some_and(|r| matches(stream, &r.0))
}

struct SecRequirementBox(SecRequirement);
// SAFETY: a requirement never changes once it was made.
unsafe impl Send for SecRequirementBox {}
unsafe impl Sync for SecRequirementBox {}

fn matches(stream: &tokio::net::UnixStream, rule: &SecRequirement) -> bool {
    // An audit token names one process for good. A process id could belong to another program a moment later.
    let mut token = [0u8; 32];
    let mut size = token.len() as libc::socklen_t;
    // SAFETY: the buffer is as long as stated.
    let result = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERTOKEN, token.as_mut_ptr().cast(), &mut size) };
    if result != 0 || size as usize != token.len() {
        return false;
    }
    let token = CFData::from_buffer(&token);
    let mut who = GuestAttributes::new();
    who.set_audit_token(token.as_concrete_TypeRef());
    runs_as(&who, rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_alone_makes_no_emulator() {
        assert!(EMULATOR.parse::<SecRequirement>().is_ok(), "the rule can be read");
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("qemu-system-aarch64");
        std::fs::copy("/bin/sleep", &fake).unwrap();
        // macOS does not start a copy of its own programs unless it is signed anew.
        assert!(std::process::Command::new("codesign").args(["-f", "-s", "-", "-i", "qemu-system-aarch64"]).arg(&fake).output().unwrap().status.success());
        let mut child = std::process::Command::new(&fake).arg("20").spawn().unwrap();
        let pid = child.id() as i32;
        let named = crate::process::path(pid).is_some_and(|p| p.ends_with("/qemu-system-aarch64"));
        let mut who = GuestAttributes::new();
        who.set_pid(pid);
        let runs = runs_as(&who, &"identifier \"qemu-system-aarch64\"".parse().unwrap());
        let accepted = is_emulator(pid);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(named && runs, "it does look like one");
        assert!(!accepted, "but Google did not sign it");
        assert!(!is_emulator(std::process::id() as i32));
    }

    #[tokio::test]
    async fn only_our_signed_app_is_accepted() {
        let (a, _b) = tokio::net::UnixStream::pair().unwrap();
        assert!(APP.parse::<SecRequirement>().is_ok(), "the rule can be read");
        assert!(!is_app(&a), "this test is not the app");
        // The same check does accept a program that fits its rule, so the refusal above means something.
        let own = "cdhash H\"0000000000000000000000000000000000000000\" or !(anchor apple)".parse().unwrap();
        assert!(matches(&a, &own));
    }
}

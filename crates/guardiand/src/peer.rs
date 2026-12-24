//! Which program is on the other end. Only our own app may change what is allowed.

use core_foundation::{base::TCFType, data::CFData};
use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement};
use std::{os::fd::AsRawFd, sync::OnceLock};

/// Our app, signed by us. A build that a debugger may enter could be steered by any program.
const APP: &str = "anchor apple generic and identifier \"com.mikepenz.guardianshield\" and certificate leaf[subject.OU] = \"6H5PB3KS9X\" \
                   and !(entitlement[\"com.apple.security.get-task-allow\"] exists)";

pub fn is_app(stream: &tokio::net::UnixStream) -> bool {
    static RULE: OnceLock<Option<SecRequirementBox>> = OnceLock::new();
    let rule = RULE.get_or_init(|| APP.parse().ok().map(SecRequirementBox));
    rule.as_ref().is_some_and(|r| matches(stream, &r.0))
}

/// Whether a running program has a signature that fits a rule.
pub fn is_signed(pid: i32, rule: &str) -> bool {
    let mut who = GuestAttributes::new();
    who.set_pid(pid);
    rule.parse().is_ok_and(|rule| fits(&who, &rule))
}

#[cfg(test)]
pub fn can_read(rule: &str) -> bool {
    rule.parse::<SecRequirement>().is_ok()
}

fn fits(who: &GuestAttributes, rule: &SecRequirement) -> bool {
    SecCode::copy_guest_with_attribues(None, who, Flags::NONE).is_ok_and(|code| code.check_validity(Flags::NONE, rule).is_ok())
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
    fits(&who, rule)
}

#[cfg(test)]
mod tests {
    use super::*;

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

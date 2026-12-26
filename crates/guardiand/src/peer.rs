//! Which program is on the other end. Only our own app may change what is allowed.

use core_foundation::{base::TCFType, data::CFData};
use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement};
use std::{
    os::fd::AsRawFd,
    sync::{Mutex, OnceLock},
};
use tokio::net::UnixStream;

/// Our app, signed by us. A build that a debugger may enter could be steered by any program, and an old one may have gaps
/// that are closed since. The number is the time of the build. Raise it whenever a gap in the app is closed.
const APP: &str = "anchor apple generic and identifier \"com.mikepenz.guardianshield\" and certificate leaf[subject.OU] = \"6H5PB3KS9X\" \
                   and !(entitlement[\"com.apple.security.get-task-allow\"] exists) and info[CFBundleVersion] >= \"202612250900\"";

/// Our app on the other end, and a word that only it was told.
///
/// A signature alone is not enough: a program could write a command and then turn itself into our app, or pass the
/// connection on. macOS names the process that used a connection last, and gives it a new token when it becomes another
/// program. So the app is recognized first, then told the word, and a command counts only if it has the word and the same
/// process used the connection last.
pub struct App {
    token: Token,
    pub word: String,
}

impl App {
    /// Nothing if it is another program.
    pub fn new(stream: &UnixStream) -> Option<Self> {
        static RULE: OnceLock<Option<SecRequirementBox>> = OnceLock::new();
        // The app asks many times a second, and looking at its signature again each time makes it wait.
        static SEEN: Mutex<Option<Token>> = Mutex::new(None);
        let seen = *SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(token) = token(stream).filter(|t| Some(*t) == seen) {
            // Whether it is still kept closed is asked every time.
            return Self::told(token).filter(|app| is_guarded(&app.token));
        }
        let app = Self::with(stream, &RULE.get_or_init(|| APP.parse().ok().map(SecRequirementBox)).as_ref()?.0)?;
        *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(app.token);
        Some(app)
    }
    fn with(stream: &UnixStream, rule: &SecRequirement) -> Option<Self> {
        Self::known(stream, rule).filter(|app| is_guarded(&app.token))
    }
    fn known(stream: &UnixStream, rule: &SecRequirement) -> Option<Self> {
        let token = token(stream)?;
        let mut who = GuestAttributes::new();
        who.set_audit_token(CFData::from_buffer(&token).as_concrete_TypeRef());
        fits(&who, rule).then(|| Self::told(token)).flatten()
    }
    /// With a new word for this connection.
    fn told(token: Token) -> Option<Self> {
        let mut word = [0; 16];
        aws_lc_rs::rand::fill(&mut word).ok()?;
        Some(Self { token, word: word.iter().map(|b| format!("{b:02x}")).collect() })
    }
    /// Whether the app itself sent what was just read.
    pub fn sent(&self, stream: &UnixStream, word: Option<&str>) -> bool {
        word == Some(self.word.as_str()) && token(stream) == Some(self.token)
    }
}

/// Whether a running program has a signature that fits a rule.
pub fn is_signed(who: &Who, rule: &str) -> bool {
    rule.parse().is_ok_and(|rule| fits(&who.0, &rule))
}

/// A running program, by the token that macOS gave it.
pub struct Who(GuestAttributes);

impl Who {
    /// As the extension writes it.
    pub fn read(hex: &str) -> Option<Self> {
        let token: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect::<Option<_>>()?;
        let token = Token::try_from(token).ok()?;
        let mut who = GuestAttributes::new();
        who.set_audit_token(CFData::from_buffer(&token).as_concrete_TypeRef());
        Some(Self(who))
    }
    #[cfg(test)]
    pub fn by_pid(pid: i32) -> Self {
        let mut who = GuestAttributes::new();
        who.set_pid(pid);
        Self(who)
    }
}

#[cfg(test)]
pub fn can_read(rule: &str) -> bool {
    rule.parse::<SecRequirement>().is_ok()
}

fn fits(who: &GuestAttributes, rule: &SecRequirement) -> bool {
    SecCode::copy_guest_with_attribues(None, who, Flags::NONE).is_ok_and(|code| code.check_validity(Flags::NONE, rule).is_ok())
}

/// Whether macOS keeps other code out of a running program. The signature only says what the file on disk was.
fn is_guarded(token: &Token) -> bool {
    // From the kernel's `codesign.h`: the signature still holds, the hardened runtime is on, and no debugger was let in.
    const VALID: u32 = 0x1;
    const RUNTIME: u32 = 0x1_0000;
    const DEBUGGABLE: u32 = 0x4;
    const DEBUGGED: u32 = 0x1000_0000;
    flags(token).is_some_and(|f| f & (VALID | RUNTIME) == VALID | RUNTIME && f & (DEBUGGABLE | DEBUGGED) == 0)
}

fn flags(token: &Token) -> Option<u32> {
    unsafe extern "C" {
        fn csops_audittoken(
            pid: libc::pid_t,
            what: libc::c_uint,
            out: *mut libc::c_void,
            size: libc::size_t,
            token: *const Token,
        ) -> libc::c_int;
    }
    // The process id is the sixth of eight numbers.
    let pid = i32::from_ne_bytes(token[20..24].try_into().ok()?);
    let mut flags = 0u32;
    // SAFETY: 0 asks for the flags, which fit into the number.
    (unsafe { csops_audittoken(pid, 0, (&raw mut flags).cast(), size_of::<u32>(), token) } == 0).then_some(flags)
}

struct SecRequirementBox(SecRequirement);
// SAFETY: a requirement never changes once it was made.
unsafe impl Send for SecRequirementBox {}
unsafe impl Sync for SecRequirementBox {}

/// Names one process for good, and only as long as it runs the same program. A process id could belong to another one a
/// moment later.
type Token = [u8; 32];

/// The process that used the other end last.
fn token(stream: &UnixStream) -> Option<Token> {
    let mut token = [0u8; 32];
    let mut size = token.len() as libc::socklen_t;
    // SAFETY: the buffer is as long as stated.
    let result =
        unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERTOKEN, token.as_mut_ptr().cast(), &mut size) };
    (result == 0 && size as usize == token.len()).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::OwnedFd;

    #[tokio::test]
    async fn a_program_is_known_by_its_token() {
        let (a, mut child) = script("exec /bin/sleep 5").await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let hex = |t: Token| t.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let sleep = "identifier \"com.apple.sleep\" and anchor apple";
        // The token of the shell from before it became another program names nobody now.
        let now = is_signed(&Who::by_pid(child.id() as i32), sleep);
        let old = Who::read(&hex(token(&a).unwrap())).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(now && !is_signed(&old, sleep));
        for bad in ["", "00", "zz", &"0".repeat(63), "é"] {
            assert!(Who::read(bad).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn a_program_without_the_guard_of_macos_is_not_accepted() {
        let any: SecRequirement = "!(anchor apple)".parse().unwrap();
        let (a, _b) = UnixStream::pair().unwrap();
        assert!(
            App::known(&a, &any).is_some() && flags(&token(&a).unwrap()).is_some_and(|f| f & 1 != 0),
            "a signed program, whose state can be read"
        );
        assert!(App::with(&a, &any).is_none(), "but tests are built without the hardened runtime");
    }

    #[tokio::test]
    async fn only_our_signed_app_is_accepted() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert!(APP.parse::<SecRequirement>().is_ok(), "the rule can be read");
        assert!(App::new(&a).is_none(), "this test is not the app");
        // The same check does accept a program that fits its rule, so the refusal above means something.
        let own = "cdhash H\"0000000000000000000000000000000000000000\" or !(anchor apple)".parse().unwrap();
        let app = App::known(&a, &own).unwrap();
        assert!(app.sent(&a, Some(&app.word)) && !app.sent(&a, None) && !app.sent(&a, Some("")));
    }

    /// Runs a script that has the other end of a connection as its input and output, and returns ours.
    async fn script(text: &str) -> (UnixStream, std::process::Child) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let other = std::os::unix::net::UnixStream::connect(&path).unwrap();
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", text])
            .stdin(OwnedFd::from(other.try_clone().unwrap()))
            .stdout(OwnedFd::from(other))
            .spawn()
            .unwrap();
        (listener.accept().await.unwrap().0, child)
    }

    #[tokio::test]
    async fn a_program_that_turns_into_the_app_can_not_have_sent_the_command() {
        let sleep: SecRequirement = "identifier \"com.apple.sleep\" and anchor apple".parse().unwrap();
        let any: SecRequirement = "anchor apple".parse().unwrap();
        let wait = || tokio::time::sleep(std::time::Duration::from_millis(400));

        // Writes first, and looks like the right program when it is checked. It never learned the word.
        let (a, mut child) = script("echo command; exec /bin/sleep 5").await;
        wait().await;
        let app = App::known(&a, &sleep).expect("the check alone is fooled");
        assert!(!app.sent(&a, None));
        child.kill().unwrap();

        // Was the right program when the word was told, and is another one now.
        let (a, mut child) = script("echo one; sleep 0.8; echo two; exec /bin/sleep 5").await;
        wait().await;
        let app = App::known(&a, &any).unwrap();
        assert!(app.sent(&a, Some(&app.word)));
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        assert!(!app.sent(&a, Some(&app.word)), "the same process, but another program");
        child.kill().unwrap();

        // Someone else writes over the connection of the right program.
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::UnixListener::bind(dir.path().join("s")).unwrap();
        let other = std::os::unix::net::UnixStream::connect(dir.path().join("s")).unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "echo one; exec /bin/sleep 5"])
            .stdout(OwnedFd::from(other.try_clone().unwrap()))
            .spawn()
            .unwrap();
        let a = listener.accept().await.unwrap().0;
        wait().await;
        let app = App::known(&a, &sleep).unwrap();
        std::io::Write::write_all(&mut &other, app.word.as_bytes()).unwrap();
        assert!(!app.sent(&a, Some(&app.word)));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

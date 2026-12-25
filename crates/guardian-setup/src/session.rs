//! The certificate for Node programs that are started from the Dock or by another app, such as editors. They do not read
//! the shell profile, so macOS gives them the variable. It goes away with the login session, so the app sets it each time.

use super::{BLOCK, CERTIFICATE, read};
use std::{io, path::Path, process::Command};

const NAME: &str = "NODE_EXTRA_CA_CERTS";
const PROFILES: [&str; 2] = [".zshenv", ".bash_profile"];

/// Asks macOS for the variables of the login session.
fn launchctl(args: &[&str]) -> io::Result<String> {
    let out = Command::new("/bin/launchctl").args(args).output()?;
    if !out.status.success() {
        return Err(io::Error::other("launchctl refused to change the login session"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Follows the setting in the shell profile: there while our block is there. A value of someone else stays.
/// Programs that already run keep what they have.
pub fn follow(home: &Path, folder: &Path) -> io::Result<()> {
    follow_with(home, folder, launchctl)
}

fn follow_with(home: &Path, folder: &Path, ask: impl Fn(&[&str]) -> io::Result<String>) -> io::Result<()> {
    let certificate = folder.join(CERTIFICATE);
    let ours = certificate.display().to_string();
    let wanted = certificate.exists()
        && PROFILES.iter().any(|p| {
            read(&home.join(p))
                .ok()
                .flatten()
                .is_some_and(|text| BLOCK.remove(&text).is_some_and(|own| own != text) && text.contains(&ours))
        });
    let now = ask(&["getenv", NAME])?;
    match (wanted, now.as_str()) {
        (true, "") => ask(&["setenv", NAME, &ours]).map(drop),
        (false, set) if set == ours => ask(&["unsetenv", NAME]).map(drop),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, fs};

    #[test]
    fn follows_the_setting_and_leaves_others_alone() {
        let (home, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir(home.path().join(".npm")).unwrap();
        let ours = folder.path().join(CERTIFICATE).display().to_string();
        let set = RefCell::new(String::new());
        let run = || {
            follow_with(home.path(), folder.path(), |args| {
                match args {
                    ["getenv", NAME] => return Ok(set.borrow().clone()),
                    ["setenv", NAME, value] => (*value).clone_into(&mut set.borrow_mut()),
                    ["unsetenv", NAME] => set.borrow_mut().clear(),
                    _ => panic!("{args:?}"),
                }
                Ok(String::new())
            })
            .unwrap();
            set.borrow().clone()
        };
        assert_eq!(run(), "", "not set up");
        for tool in crate::check(home.path(), "/bin/zsh", folder.path()).unwrap() {
            crate::apply(&tool).unwrap();
        }
        assert_eq!(run(), "", "a certificate that is not there would only cause warnings");
        fs::write(&ours, "").unwrap();
        assert_eq!((run(), run()), (ours.clone(), ours.clone()));
        crate::undo(home.path()).unwrap();
        assert_eq!(run(), "");
        "/company.pem".clone_into(&mut set.borrow_mut());
        assert_eq!(run(), "/company.pem");
        for tool in crate::check(home.path(), "/bin/zsh", folder.path()).unwrap() {
            crate::apply(&tool).unwrap();
        }
        assert_eq!(run(), "/company.pem");
    }
}
